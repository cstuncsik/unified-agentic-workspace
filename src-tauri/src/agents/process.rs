//! Ownership shared by native tools, capability checks, delegates and MCP.
//! Keep the child handle until reaped, even if a stream fails or stdout closes.
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
    sync::watch,
    time::{sleep, timeout},
};

const START: &str = "Could not launch the process. Check the executable and its permissions.";
const STOP: &str = "Stopped. Check for partial changes.";
const CLEANUP: &str = "Process cleanup unconfirmed. Check for running processes and review the checkout before recovering the writer.";
const LIMIT: &str = "Process output exceeded the size limit.";

#[cfg(unix)]
#[path = "unix.rs"]
mod unix;
#[cfg(unix)]
pub(super) use unix::Group;

pub(crate) struct OwnedProcess {
    group: Group,
    pub child: Child,
}

impl OwnedProcess {
    pub(crate) fn spawn(mut cmd: Command) -> Result<Self, String> {
        cmd.kill_on_drop(true);
        #[cfg(unix)]
        let witness = unix::prepare(&mut cmd)?;
        #[cfg(windows)]
        windows::prepare(&mut cmd);
        let child = cmd.spawn().map_err(|_| START)?;
        #[cfg(unix)]
        let group = Group::own(&child, witness)?;
        #[cfg(windows)]
        let group = Group::own(&child)?;
        Ok(Self { group, child })
    }

    pub(crate) async fn shutdown(&mut self) -> Result<(), String> {
        self.child.stdin.take();
        // Give the leader a chance to reap descendants before escalation.
        let grace = Duration::from_millis(200);
        #[cfg(unix)]
        self.group.track();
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

#[derive(Default)]
pub(crate) struct Outcome {
    pub success: bool,
    pub exit_code: Option<i32>,
    pub uncertain: bool,
    pub text: String,
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cost: Option<f64>,
}
impl Outcome {
    pub(super) fn failed(message: &str) -> Self {
        Self {
            text: message.into(),
            ..Self::default()
        }
    }
}

async fn read(
    stream: impl AsyncRead + Unpin,
    out: &mut Vec<u8>,
    max: usize,
) -> Result<(), &'static str> {
    stream
        .take(max as u64 + 1)
        .read_to_end(out)
        .await
        .map_err(|_| "Could not read the process output.")?;
    if out.len() > max {
        return Err(LIMIT);
    }
    Ok(())
}

/// Capture both streams concurrently and cap before decoding. Neither command
/// lines nor process output are sent to application logging or event diagnostics.
pub(super) async fn run(
    mut cmd: Command,
    input: &[u8],
    mut cancel: watch::Receiver<bool>,
    mut progress: impl FnMut(&str) + Send,
    max: usize,
    time: Duration,
) -> Outcome {
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if *cancel.borrow() || cancel.has_changed().is_err() {
        return Outcome::failed(STOP);
    }
    let Ok(mut process) = OwnedProcess::spawn(cmd) else {
        return Outcome::failed(START);
    };
    progress("Process started");
    let mut stdout = vec![];
    let mut stderr = vec![];
    let status = {
        let child = &mut process.child;
        let attempt = async {
            let mut stdin = child.stdin.take().ok_or(START)?;
            let output = child.stdout.take().ok_or(START)?;
            let error = child.stderr.take().ok_or(START)?;
            let send = async move {
                stdin
                    .write_all(input)
                    .await
                    .map_err(|_| "The process rejected its input.")
            };
            let wait = async {
                child
                    .wait()
                    .await
                    .map_err(|_| "Could not wait for the process.")
            };
            let (_, _, _, status) = tokio::try_join!(
                send,
                read(output, &mut stdout, max),
                read(error, &mut stderr, max),
                wait
            )?;
            Ok(status)
        };
        tokio::pin!(attempt);
        let deadline = sleep(time);
        tokio::pin!(deadline);
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut ticks = 0;
        loop {
            tokio::select! {biased;
                _=cancel.wait_for(|v|*v)=>break Err(STOP),
                _=&mut deadline=>break Err("The process timed out."),
                result=&mut attempt=>break result,
                _=tick.tick()=>{
                    #[cfg(unix)]
                    process.group.track();
                    ticks+=1;
                    if ticks%20==0{ progress("Process running"); }
                }
            }
        }
    };
    if process.shutdown().await.is_err() {
        return Outcome {
            uncertain: true,
            ..Outcome::failed(CLEANUP)
        };
    }
    let status = match status {
        Ok(status) => status,
        Err(message) => return Outcome::failed(message),
    };
    if !stderr.is_empty() {
        stdout.push(b'\n');
        stdout.extend(stderr);
    }
    Outcome {
        success: status.success(),
        exit_code: status.code(),
        text: String::from_utf8_lossy(&stdout).into_owned(),
        ..Outcome::default()
    }
}

pub(crate) async fn command(
    program: &str,
    args: &[String],
    cwd: &str,
    cancel: watch::Receiver<bool>,
    progress: impl FnMut(&str) + Send,
) -> Outcome {
    if !std::path::Path::new(program).is_absolute()
        || (cfg!(windows) && !program.to_ascii_lowercase().ends_with(".exe"))
    {
        return Outcome::failed("Choose an absolute executable path.");
    }
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .envs(super::environment(false))
        .args(args)
        .current_dir(cwd);
    let mut result = run(
        cmd,
        b"",
        cancel,
        progress,
        15 * 1024,
        Duration::from_secs(3600),
    )
    .await;
    result.text = crate::mcp::redacted(result.text, None, None);
    result
}
#[cfg(windows)]
pub(super) use windows::Group;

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

    pub(crate) struct Group(OwnedHandle);
    pub(crate) fn prepare(cmd: &mut Command) {
        cmd.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
        if let Some(root) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", root);
        }
    }

    impl Group {
        pub(crate) fn own(child: &Child) -> Result<Self, String> {
            let pid = child.id().ok_or(START)?;
            let process = child.raw_handle().ok_or(START)?;
            Self::assign(process, Some(pid))
        }
        pub(crate) fn terminal(child: &dyn portable_pty::Child) -> Result<Self, String> {
            Self::assign(child.as_raw_handle().ok_or(START)?, None)
        }
        fn assign(
            process: std::os::windows::io::RawHandle,
            suspended: Option<u32>,
        ) -> Result<Self, String> {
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
                let Some(pid) = suspended else {
                    return Ok(group);
                };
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
        pub(crate) fn active(&self) -> bool {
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
        pub(crate) fn terminate(&self) {
            self.kill();
        }
        pub(crate) fn kill(&self) {
            // SAFETY: we own the private job until this guard is dropped.
            unsafe {
                TerminateJobObject(self.0.as_raw_handle(), 1);
            }
        }
        pub(crate) fn release(&mut self) {} // OwnedHandle closes on drop.
    }
}
