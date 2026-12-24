//! Only the local one-shot protocol is eligible for automatic delegation.
//! Constrain it at launch independently of anything the executable reports.
//! Deny launch if any required OS mechanism is unavailable.
use tokio::process::Command;

pub(super) const UNAVAILABLE: &str =
    "Cannot confine this agent here. Use a model with reviewed native tools.";

#[cfg(target_os = "macos")]
pub(super) fn restricted(program: &str) -> Result<Command, String> {
    if !std::path::Path::new("/usr/bin/sandbox-exec").is_file() {
        return Err(UNAVAILABLE.into());
    }
    // Fixed profile, no interpolation of code from paths or the repository.
    let mut command = Command::new("/usr/bin/sandbox-exec");
    command.arg("-D").arg(format!("PROGRAM={program}")).args([
        "-p",
        r#"
        (version 1)
        (deny default)
        (allow sysctl-read)
        (import "dyld-support.sb")
        (allow file-read* file-map-executable
            (subpath "/usr/lib") (subpath "/System/Library")
            (literal "/dev/null") (literal "/dev/urandom") (literal "/private/var/select/sh")
            (literal "/bin/sh") (literal "/bin/bash") (literal "/bin/sleep")
            (literal (param "PROGRAM")))
        (allow process-exec
            (literal "/bin/sh") (literal "/bin/bash") (literal "/bin/sleep")
            (literal (param "PROGRAM")))
    "#,
        program,
    ]);
    command.current_dir("/");
    Ok(command)
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub(super) use linux::restricted;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod linux {
    use super::*;
    use std::{
        fs::File,
        os::fd::{AsRawFd, FromRawFd, OwnedFd},
    };

    // linux/landlock.h ABI 3. Handle all rights through TRUNCATE. Even
    // O_RDONLY|O_TRUNC must be denied for files outside the read allowlist.
    #[repr(C, packed)]
    struct PathBeneath {
        allowed_access: u64,
        parent_fd: i32,
    }
    fn rules(program: &str) -> Result<OwnedFd, String> {
        const HANDLED: u64 = (1 << 15) - 1;
        const EXECUTE: u64 = 1;
        const READ: u64 = 1 << 2;
        // SAFETY: ABI 3 ruleset_attr contains one u64. A nonnegative syscall
        // result is a newly allocated FD, transferred exactly once to OwnedFd.
        let fd = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, &HANDLED, 8, 0) };
        if fd < 0 {
            return Err(UNAVAILABLE.into());
        }
        let rules = unsafe { OwnedFd::from_raw_fd(fd as i32) };
        for path in [
            program,
            "/bin/sh",
            "/bin/sleep",
            "/lib",
            "/lib64",
            "/usr/lib",
            "/etc/ld.so.cache",
            "/lib/ld-linux-aarch64.so.1",
            "/lib64/ld-linux-x86-64.so.2",
        ] {
            let file = match File::open(path) {
                Ok(f) => f,
                Err(_) if path != program => continue,
                Err(_) => return Err(UNAVAILABLE.into()),
            };
            let allowed_access = if path == program
                || path == "/bin/sh"
                || path == "/bin/sleep"
                || path.contains("/ld-linux-")
            {
                READ | EXECUTE
            } else {
                READ
            };
            let rule = PathBeneath {
                allowed_access,
                parent_fd: file.as_raw_fd(),
            };
            // SAFETY: path_beneath attr is packed as specified by the syscall.
            if unsafe { libc::syscall(libc::SYS_landlock_add_rule, rules.as_raw_fd(), 1, &rule, 0) }
                != 0
            {
                return Err(UNAVAILABLE.into());
            }
        }
        Ok(rules)
    }

    fn filter() -> Vec<libc::sock_filter> {
        use libc::*;
        // seccomp_data starts with the syscall number followed by AUDIT_ARCH.
        // An explicit allowlist also excludes alternate and x32 syscall ABIs.
        const ARCH: u32 = if cfg!(target_arch = "aarch64") {
            0xc00000b7
        } else {
            0xc000003e
        };
        let insn = |code, k, jt, jf| sock_filter { code, k, jt, jf };
        let mut filter = vec![
            insn(0x20, 4, 0, 0),
            insn(0x15, ARCH, 1, 0),
            insn(0x06, SECCOMP_RET_KILL_PROCESS, 0, 0),
            insn(0x20, 0, 0, 0),
        ];
        // Standard I/O, time, memory and dynamic linking only. No network,
        // process creation, directory enumeration or filesystem mutations.
        for syscall in [
            SYS_execve,
            SYS_read,
            SYS_write,
            SYS_writev,
            SYS_readv,
            SYS_pread64,
            SYS_close,
            SYS_openat,
            SYS_fstat,
            SYS_newfstatat,
            SYS_lseek,
            SYS_fcntl,
            SYS_dup,
            SYS_dup3,
            SYS_getcwd,
            SYS_faccessat,
            SYS_readlinkat,
            SYS_mmap,
            SYS_mprotect,
            SYS_munmap,
            SYS_mremap,
            SYS_brk,
            SYS_madvise,
            SYS_futex,
            SYS_clock_gettime,
            SYS_clock_nanosleep,
            SYS_gettimeofday,
            SYS_nanosleep,
            SYS_getrandom,
            SYS_set_tid_address,
            SYS_getpid,
            SYS_gettid,
            SYS_getppid,
            SYS_getuid,
            SYS_geteuid,
            SYS_getgid,
            SYS_getegid,
            SYS_rt_sigaction,
            SYS_rt_sigprocmask,
            SYS_rt_sigreturn,
            SYS_sigaltstack,
            SYS_set_robust_list,
            SYS_rseq,
            SYS_sched_getaffinity,
            SYS_exit,
            SYS_exit_group,
            #[cfg(target_arch = "x86_64")]
            SYS_arch_prctl,
            #[cfg(target_arch = "x86_64")]
            SYS_access,
            #[cfg(target_arch = "x86_64")]
            SYS_dup2,
            #[cfg(target_arch = "x86_64")]
            SYS_readlink,
        ] {
            filter.push(insn(0x15, syscall as u32, 0, 1));
            filter.push(insn(0x06, SECCOMP_RET_ALLOW, 0, 0));
        }
        filter.push(insn(0x06, SECCOMP_RET_ERRNO | EPERM as u32, 0, 0));
        filter
    }

    pub(crate) fn restricted(program: &str) -> Result<Command, String> {
        let rules = rules(program)?;
        let mut filter = filter();
        let mut cmd = Command::new(program);
        cmd.current_dir("/");
        // SAFETY: allocate and open everything before fork. This callback only
        // invokes kernel operations against owned, live storage. Failure stops
        // exec. No weaker fallback is permitted.
        unsafe {
            cmd.pre_exec(move || {
                let program = libc::sock_fprog {
                    len: filter.len() as u16,
                    filter: filter.as_mut_ptr(),
                };
                if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
                    || libc::syscall(libc::SYS_landlock_restrict_self, rules.as_raw_fd(), 0) != 0
                    || libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program) != 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Ok(cmd)
    }
}

#[cfg(not(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
)))]
pub(super) fn restricted(_: &str) -> Result<Command, String> {
    Err(UNAVAILABLE.into())
}
