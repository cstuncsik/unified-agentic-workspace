use super::{run, Command};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;

const SCRIPT: &str = include_str!("task.ps1");

pub(super) const LABEL: &str = "Windows Task Scheduler";
pub(super) const HELP: &str = "Task Scheduler unavailable. Check your signed-in account’s task permissions and reopen UAW. Run now is still available.";

pub(super) fn configure(worker: Option<&str>) -> Result<(), String> {
    installed(worker, None)
}

pub(super) fn remove_installed(path: &str) -> Result<(), String> {
    installed(None, Some(path))
}

fn installed(worker: Option<&str>, uninstall: Option<&str>) -> Result<(), String> {
    let cmd = command(worker, uninstall, SCRIPT)?;
    match run(cmd)?.status.code() {
        Some(0) => Ok(()),
        Some(2) => {
            Err("A different scheduled task uses UAW’s name. Review it in Task Scheduler.".into())
        }
        Some(10) => Err("Couldn’t connect to Windows Task Scheduler. Check the service and reopen UAW.".into()),
        Some(11) => Err("Couldn’t read scheduled tasks. Check the Task Scheduler service and your account permissions.".into()),
        Some(12) => Err("Couldn’t register the repeating task. Check Task Scheduler permissions and reopen UAW.".into()),
        Some(13) => Err("Couldn’t remove the scheduled task. Wait for the worker to stop and retry.".into()),
        Some(20..=29) => Err("The saved Windows task did not match UAW. Review it in Task Scheduler before retrying.".into()),
        _ => Err(HELP.into()),
    }
}

fn command(worker: Option<&str>, uninstall: Option<&str>, script: &str) -> Result<Command, String> {
    let root = PathBuf::from(std::env::var_os("SystemRoot").ok_or(HELP)?);
    let system = root.join("System32");
    let shell = system.join(r"WindowsPowerShell\v1.0");
    let mut cmd = Command::new(shell.join("powershell.exe"));
    cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .current_dir(&system)
        .env_clear()
        // Use only Windows system tools and its built-in PowerShell, including
        // when the desktop was opened from a different PowerShell version.
        .env("PSModulePath", shell.join("Modules"))
        .env("ComSpec", system.join("cmd.exe"))
        .env(
            "PATH",
            std::env::join_paths([shell, system, root]).map_err(|_| HELP)?,
        );
    for key in [
        "SystemRoot",
        "WINDIR",
        "SystemDrive",
        "ProgramData",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "ProgramFiles",
        "COMPUTERNAME",
        "USERNAME",
        "USERDOMAIN",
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
        script,
    ]);
    Ok(cmd)
}

// Exercise the production command, environment and ownership rules. The
// one-shot worker test uses a different script and inherited environment.
#[cfg(all(test, debug_assertions))]
#[test]
#[ignore = "requires a signed-in Windows test session"]
fn recurring_registration() {
    let prefix = "io.n8n.uaw.v1.wake.";
    assert_eq!(SCRIPT.matches(prefix).count(), 1);
    let name = format!("io.n8n.uaw.probe.{}.", crate::util::new_id());
    let script = SCRIPT
        .replace(prefix, &name)
        // The CI diagnostic is the failing line number plus 100. Keep
        // command lines and raw OS error messages out of the runner log.
        .replace(
            "trap { exit $failureStage }",
            "trap { exit (100 + $_.InvocationInfo.ScriptLineNumber) }",
        )
        .replace("AddMinutes(1)", "AddHours(1)");
    assert!(script.contains("AddHours(1)"));
    let probe = std::env::current_exe().unwrap();
    let path = probe.to_str().unwrap();
    let invoke = |worker, uninstall| {
        let cmd = command(worker, uninstall, &script).unwrap();
        run(cmd).map(|result| result.status.code())
    };
    let created = invoke(Some(path), None);
    let conflict = invoke(None, Some("another installation"));
    let cleanup = invoke(None, Some(path));
    assert_eq!(
        created,
        Ok(Some(0)),
        "register a repeating task (stale removal {conflict:?}, owner cleanup {cleanup:?})"
    );
    assert_eq!(conflict, Ok(Some(2)), "a stale copy must refuse removal");
    assert_eq!(cleanup, Ok(Some(0)), "remove the test registration");
}
