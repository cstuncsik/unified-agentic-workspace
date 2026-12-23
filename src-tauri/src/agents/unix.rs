//! Private PGIDs handle ordinary descendants. Track observed children by
//! PID and birth time too, since setsid and job control leave that group.
//! A surviving inherited pipe writer is evidence that cleanup is uncertain,
//! even if a fast double-fork disappeared between snapshots.
use super::{Child, Command, START};
use std::{collections::HashMap, io::PipeReader, os::fd::AsRawFd};

pub(crate) struct Group {
    pid: i32,
    birth: Option<u64>,
    seen: HashMap<i32, u64>,
    witness: Option<PipeReader>,
    overflow: bool,
}
pub(super) fn prepare(cmd: &mut Command) -> Result<PipeReader, String> {
    let (reader, writer) = std::io::pipe().map_err(|_| START)?;
    cmd.process_group(0);
    // SAFETY: fcntl is async-signal-safe. Only the child's copy of this
    // dedicated pipe descriptor loses CLOEXEC. No parent descriptors change.
    unsafe {
        cmd.pre_exec(move || {
            if libc::fcntl(writer.as_raw_fd(), libc::F_SETFD, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok(reader)
}

#[cfg(target_os = "macos")]
fn info(pid: i32) -> Option<(i32, u64)> {
    let mut b = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let len = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: output size and flavor match. Read only a complete reply.
    unsafe {
        if libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, b.as_mut_ptr().cast(), len) != len {
            return None;
        }
        let b = b.assume_init();
        Some((
            b.pbi_ppid as i32,
            b.pbi_start_tvsec * 1_000_000 + b.pbi_start_tvusec,
        ))
    }
}
#[cfg(target_os = "macos")]
fn children(pid: i32) -> Vec<i32> {
    let mut pids = vec![0i32; 257];
    // SAFETY: pass the actual byte length of live, writable PID storage.
    unsafe {
        libc::proc_listchildpids(
            pid,
            pids.as_mut_ptr().cast(),
            std::mem::size_of_val(pids.as_slice()) as i32,
        );
    }
    pids.retain(|p| *p > 1);
    pids
}
#[cfg(target_os = "linux")]
fn info(pid: i32) -> Option<(i32, u64)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
    Some((fields.nth(1)?.parse().ok()?, fields.nth(17)?.parse().ok()?))
}
#[cfg(target_os = "linux")]
fn children(pid: i32) -> Vec<i32> {
    let mut result = vec![];
    if let Ok(threads) = std::fs::read_dir(format!("/proc/{pid}/task")) {
        for task in threads.flatten().take(1024) {
            if let Ok(list) = std::fs::read_to_string(task.path().join("children")) {
                result.extend(
                    list.split_whitespace()
                        .take(257)
                        .filter_map(|s| s.parse::<i32>().ok())
                        .filter(|p| *p > 1),
                );
                if result.len() > 256 {
                    break;
                }
            }
        }
    }
    result
}

impl Group {
    pub(super) fn own(child: &Child, witness: PipeReader) -> Result<Self, String> {
        Self::new(child.id(), Some(witness))
    }
    pub(crate) fn terminal(child: &dyn portable_pty::Child) -> Result<Self, String> {
        // portable-pty calls setsid before exec.
        Self::new(child.process_id(), None)
    }
    fn new(pid: Option<u32>, witness: Option<PipeReader>) -> Result<Self, String> {
        let pid = pid
            .filter(|p| *p > 1 && *p <= i32::MAX as u32)
            .ok_or(START)? as i32;
        Ok(Self {
            pid,
            birth: info(pid).map(|v| v.1),
            seen: HashMap::new(),
            witness,
            overflow: false,
        })
    }
    pub(crate) fn track(&mut self) {
        self.seen
            .retain(|pid, born| info(*pid).is_some_and(|i| i.1 == *born));
        let mut parents: Vec<_> = self.seen.iter().map(|(p, b)| (*p, *b)).collect();
        if let Some(b) = self.birth {
            parents.push((self.pid, b));
        }
        while let Some((parent, birth)) = parents.pop() {
            if info(parent).is_none_or(|i| i.1 != birth) {
                continue;
            }
            for pid in children(parent) {
                if self.seen.len() >= 256 {
                    self.overflow = true;
                    return;
                }
                if self.seen.contains_key(&pid) {
                    continue;
                }
                if let Some((ppid, start)) = info(pid) {
                    if ppid == parent {
                        self.seen.insert(pid, start);
                        parents.push((pid, start));
                    }
                }
            }
        }
    }
    fn signal(&self, signal: i32) -> bool {
        if self.pid <= 1 {
            return false;
        }
        // SAFETY: never signal PID 0, -1 or our group. Revalidate the birth
        // time of individually tracked processes immediately before signaling.
        // A newly reused group ID identifies somebody else's work. Preserve
        // the uncertainty marker and do not signal a replacement leader.
        if self
            .birth
            .zip(info(self.pid))
            .is_some_and(|(birth, (_, now))| birth != now)
        {
            return true;
        }
        let mut alive = unsafe { libc::kill(-self.pid, signal) } == 0
            || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH);
        for (&pid, &start) in &self.seen {
            if pid > 1 && info(pid).is_some_and(|i| i.1 == start) {
                alive = true;
                if signal != 0 {
                    unsafe {
                        libc::kill(pid, signal);
                    }
                }
            }
        }
        alive
    }
    pub(crate) fn active(&self) -> bool {
        self.overflow
            || self.signal(0)
            || self.witness.as_ref().is_some_and(|pipe| {
                let mut fd = libc::pollfd {
                    fd: pipe.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: poll examines one borrowed descriptor without blocking.
                unsafe { libc::poll(&mut fd, 1, 0) != 1 || fd.revents & libc::POLLHUP == 0 }
            })
    }
    pub(crate) fn terminate(&self) {
        self.signal(libc::SIGTERM);
    }
    pub(crate) fn kill(&self) {
        self.signal(libc::SIGKILL);
    }
    pub(crate) fn release(&mut self) {
        self.pid = 0;
    }
}
impl Drop for Group {
    fn drop(&mut self) {
        self.kill();
    }
}
