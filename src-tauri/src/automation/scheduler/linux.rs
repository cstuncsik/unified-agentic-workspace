use super::{registration, run, Command, CONFLICT, NAME};

pub(super) const LABEL: &str = "systemd user timer";
pub(super) const HELP: &str = "No working systemd user timer. Check systemctl --user in your desktop session and reopen UAW. Run now is still available.";
const HEADER: &str = "# Managed by UAW v1\n";

pub(super) fn service(path: &str) -> String {
    // ':' disables variable expansion. '%' specifiers still need escaping.
    let path = path
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    format!(
        "{HEADER}[Service]\nType=exec\nExecStart=\":{path}\" --run-due\nStandardOutput=null\nStandardError=null\n"
    )
}

fn systemctl(args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new("/usr/bin/systemctl");
    cmd.env_clear();
    for key in [
        "HOME",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "XDG_CONFIG_HOME",
    ] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd.args(["--user", "--no-pager", "--no-ask-password"])
        .args(args);
    let output = run(cmd)?;
    if !output.status.success() {
        return Err(HELP.into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub(super) fn configure(worker: Option<&str>) -> Result<(), String> {
    installed(worker, None)
}

pub(super) fn remove_installed(path: &str) -> Result<(), String> {
    installed(None, Some(path))
}

fn installed(worker: Option<&str>, uninstall: Option<&str>) -> Result<(), String> {
    let dir = dirs::config_dir().ok_or(HELP)?.join("systemd/user");
    let timer = format!("{NAME}.timer");
    let task = format!("{NAME}.service");
    let timer_file = dir.join(&timer);
    let service_file = dir.join(&task);
    let old_timer = registration::existing(&timer_file, HEADER)?;
    let old_task = registration::existing(&service_file, HEADER)?;
    if old_timer.is_none() && old_task.is_none() && worker.is_none() {
        return Ok(());
    }
    if uninstall.is_some_and(|path| old_task.as_deref() != Some(service(path).as_str())) {
        return Err(CONFLICT.into());
    }
    // A same-name unit from another search path must not be shadowed.
    for (unit, path) in [(&timer, &timer_file), (&task, &service_file)] {
        let fragment = systemctl(&["show", unit, "--property=FragmentPath", "--value"])?;
        if !fragment.is_empty() && std::path::Path::new(&fragment) != path {
            return Err(CONFLICT.into());
        }
    }
    if worker.is_none() && old_timer.is_some() {
        // Disable the timer alone. Let the engine cancel any active service.
        systemctl(&["disable", "--now", &timer])?;
    }
    let timing = format!(
        "{HEADER}[Timer]\nOnActiveSec=1s\nOnCalendar=minutely\nAccuracySec=1s\n\n[Install]\nWantedBy=timers.target\n"
    );
    registration::update(
        &service_file,
        old_task.as_deref(),
        worker.map(service).as_deref(),
    )?;
    registration::update(
        &timer_file,
        old_timer.as_deref(),
        worker.map(|_| timing.as_str()),
    )?;
    systemctl(&["daemon-reload"])?;
    if worker.is_some() {
        systemctl(&["enable", "--now", &timer])?;
        systemctl(&["is-active", "--quiet", &timer])?;
    }
    Ok(())
}
