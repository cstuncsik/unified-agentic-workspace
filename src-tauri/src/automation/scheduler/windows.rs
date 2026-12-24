use super::{run, Command};
use std::os::windows::process::CommandExt;

pub(super) const LABEL: &str = "Windows Task Scheduler";
pub(super) const HELP: &str = "Task Scheduler unavailable. Check your signed-in account’s task permissions and reopen UAW. Run now is still available.";

pub(super) fn configure(worker: Option<&str>) -> Result<(), String> {
    installed(worker, None)
}

pub(super) fn remove_installed(path: &str) -> Result<(), String> {
    installed(None, Some(path))
}

fn installed(worker: Option<&str>, uninstall: Option<&str>) -> Result<(), String> {
    let root = std::env::var_os("SystemRoot").ok_or(HELP)?;
    let shell =
        std::path::PathBuf::from(&root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut cmd = Command::new(shell);
    cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .env_clear();
    for key in [
        "SystemRoot",
        "WINDIR",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "LOCALAPPDATA",
        "ProgramFiles",
    ] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    // Never interpolate the install path into the script or command line.
    cmd.env("UAW_UNINSTALL", uninstall.unwrap_or_default());
    cmd.env("UAW_WORKER", worker.unwrap_or_default()).args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        include_str!("task.ps1"),
    ]);
    match run(cmd)?.status.code() {
        Some(0) => Ok(()),
        Some(2) => {
            Err("A different scheduled task uses UAW’s name. Review it in Task Scheduler.".into())
        }
        _ => Err(HELP.into()),
    }
}
