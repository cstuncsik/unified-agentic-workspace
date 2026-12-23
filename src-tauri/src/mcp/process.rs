//! Each connection owns one process group or Windows Job Object. Neither the
//! shell nor the user's inherited environment participates in RPC dispatch.
use super::{reply, Server, DISCONNECTED, LIMIT, OVERSIZE};
use serde_json::Value;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::{sleep, timeout},
};

const START: &str =
    "Could not start the MCP server. Check the executable, permissions and arguments.";
const CLEANUP: &str =
    "Could not confirm MCP process cleanup. Check the server before trying again.";

pub(super) struct Process {
    group: Group,
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Process {
    pub fn spawn(server: &Server, key: Option<&str>) -> Result<Self, String> {
        let mut cmd = Command::new(&server.endpoint);
        cmd.current_dir(Path::new(&server.endpoint).parent().ok_or(START)?)
            .args(&server.args)
            .env_clear()
            .envs(&server.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let (Some(name), Some(key)) = (&server.secret_env, key) {
            cmd.env(name, key);
        }
        #[cfg(unix)]
        cmd.process_group(0);
        #[cfg(windows)]
        windows::prepare(&mut cmd);
        let mut child = cmd.spawn().map_err(|_| START)?;
        let group = Group::own(&child)?;
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().ok_or(START)?);
        Ok(Self {
            child,
            group,
            input,
            output,
        })
    }

    pub async fn send(&mut self, message: &Value) -> Result<Value, String> {
        let mut bytes = serde_json::to_vec(message).map_err(|_| DISCONNECTED)?;
        bytes.push(b'\n');
        self.input
            .as_mut()
            .ok_or(DISCONNECTED)?
            .write_all(&bytes)
            .await
            .map_err(|_| DISCONNECTED)?;
        let Some(id) = message["id"].as_u64() else {
            return Ok(Value::Null);
        };
        let read = self.receive(id);
        if message["method"] == "server/discover" {
            // Some pre-2026 servers silently ignore requests before initialize.
            return timeout(Duration::from_secs(2), read)
                .await
                .unwrap_or(Ok(Value::Null));
        }
        read.await
    }

    async fn receive(&mut self, id: u64) -> Result<Value, String> {
        let mut remaining = LIMIT;
        loop {
            let mut line = Vec::new();
            let n = (&mut self.output)
                .take(remaining as u64 + 1)
                .read_until(b'\n', &mut line)
                .await
                .map_err(|_| DISCONNECTED)?;
            remaining = remaining.checked_sub(n).ok_or(OVERSIZE)?;
            if !line.ends_with(b"\n") {
                return Err(DISCONNECTED.into());
            }
            if let Some(response) = reply(&line, id)? {
                return Ok(response);
            }
        }
    }

    pub async fn shutdown(&mut self) -> Result<(), String> {
        self.input.take();
        // Try EOF first, then allow the leader to reap its own descendants
        // during SIGTERM. A leader exiting does not imply the group exited.
        let grace = Duration::from_millis(200);
        if timeout(grace, self.child.wait()).await.is_err() || self.group.active() {
            self.group.terminate();
            sleep(grace).await;
            if self.group.active() {
                self.group.kill();
            }
        }
        timeout(Duration::from_millis(600), self.child.wait())
            .await
            .map_err(|_| CLEANUP)?
            .map_err(|_| CLEANUP)?;
        for _ in 0..20 {
            if !self.group.active() {
                self.group.release();
                return Ok(());
            }
            sleep(Duration::from_millis(20)).await;
        }
        Err(CLEANUP.into())
    }
}

#[cfg(unix)]
struct Group(i32);

#[cfg(unix)]
impl Group {
    fn own(child: &Child) -> Result<Self, String> {
        let pid = child.id().ok_or(START)?;
        if pid <= 1 || pid > i32::MAX as u32 {
            return Err(START.into());
        }
        Ok(Self(pid as i32))
    }
    fn signal(&self, signal: i32) -> bool {
        // SAFETY: the negative PGID is the private group created above. It
        // cannot select our own group (0), or all processes (-1).
        self.0 > 1
            && (unsafe { libc::kill(-self.0, signal) } == 0
                || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH))
    }
    fn active(&self) -> bool {
        self.signal(0)
    }
    fn terminate(&self) {
        self.signal(libc::SIGTERM);
    }
    fn kill(&self) {
        self.signal(libc::SIGKILL);
    }
    fn release(&mut self) {
        self.0 = 0;
    }
}

#[cfg(unix)]
impl Drop for Group {
    fn drop(&mut self) {
        // Covers an aborted future. Tokio also reaps the child on drop.
        self.kill();
    }
}

#[cfg(windows)]
use windows::Group;

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{
        mem::size_of,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr::null,
    };
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::{Diagnostics::ToolHelp::*, JobObjects::*, Threading::*},
    };

    pub(super) struct Group(OwnedHandle);
    pub(super) fn prepare(cmd: &mut Command) {
        cmd.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
        if let Some(root) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", root);
        }
    }

    impl Group {
        pub(super) fn own(child: &Child) -> Result<Self, String> {
            let pid = child.id().ok_or(START)?;
            let process = child.raw_handle().ok_or(START)?;
            // SAFETY: Windows handles below have a single owner. The borrowed
            // process handle remains valid for the duration of the call. Start
            // suspended to prevent spawning outside the job before assignment.
            unsafe {
                let job = CreateJobObjectW(null(), null());
                if job.is_null() {
                    return Err(START.into());
                }
                let group = Self(OwnedHandle::from_raw_handle(job));
                let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                ) == 0
                    || AssignProcessToJobObject(job, process) == 0
                {
                    return Err(START.into());
                }
                // std::process does not expose the primary thread handle.
                let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
                if snap == INVALID_HANDLE_VALUE {
                    return Err(START.into());
                }
                let _snapshot = OwnedHandle::from_raw_handle(snap);
                let mut entry = THREADENTRY32 {
                    dwSize: size_of::<THREADENTRY32>() as u32,
                    ..Default::default()
                };
                let mut ok = Thread32First(snap, &mut entry);
                while ok != 0 {
                    if entry.th32OwnerProcessID == pid {
                        let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                        if thread.is_null() {
                            return Err(START.into());
                        }
                        let _owned = OwnedHandle::from_raw_handle(thread);
                        if ResumeThread(thread) != 1 {
                            return Err(START.into());
                        }
                        return Ok(group);
                    }
                    ok = Thread32Next(snap, &mut entry);
                }
                Err(START.into())
            }
        }
        pub(super) fn active(&self) -> bool {
            let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
            // SAFETY: the output pointer refers to a live structure of this size.
            let ok = unsafe {
                QueryInformationJobObject(
                    self.0.as_raw_handle(),
                    JobObjectBasicAccountingInformation,
                    (&mut info as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                    size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                    std::ptr::null_mut(),
                )
            };
            ok == 0 || info.ActiveProcesses != 0
        }
        pub(super) fn terminate(&self) {
            self.kill();
        }
        pub(super) fn kill(&self) {
            // SAFETY: we own the private job until this guard is dropped.
            unsafe {
                TerminateJobObject(self.0.as_raw_handle(), 1);
            }
        }
        pub(super) fn release(&mut self) {} // OwnedHandle closes on drop.
    }
}
