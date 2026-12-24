use super::{registration, run, Command, Duration, Instant, CONFLICT, NAME};

pub(super) const LABEL: &str = "macOS launchd";
pub(super) const HELP: &str = "launchd unavailable. Reopen UAW in your desktop session and check Login Items & Extensions in System Settings.";
const HEADER: &str = "<!-- Managed by UAW v1 -->\n";

pub(super) fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(super) fn plist(label: &str, path: &str) -> String {
    let path = xml(path);
    format!(
        r#"{HEADER}<plist version="1.0"><dict>
<key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array><string>{path}</string><string>--run-due</string></array>
<key>RunAtLoad</key><true/>
<key>StartInterval</key><integer>60</integer>
<key>LimitLoadToSessionType</key><string>Aqua</string>
</dict></plist>
"#
    )
}

pub(super) fn domain() -> String {
    format!("gui/{}", unsafe { libc::getuid() })
}

pub(super) fn launch(args: &[&str]) -> Result<std::process::Output, String> {
    let mut cmd = Command::new("/bin/launchctl");
    cmd.env_clear().args(args);
    run(cmd)
}

pub(super) fn configure(worker: Option<&str>) -> Result<(), String> {
    installed(worker, None)
}

pub(super) fn remove_installed(path: &str) -> Result<(), String> {
    installed(None, Some(path))
}

fn installed(worker: Option<&str>, uninstall: Option<&str>) -> Result<(), String> {
    let file = dirs::home_dir()
        .ok_or(HELP)?
        .join("Library/LaunchAgents")
        .join(format!("{NAME}.plist"));
    if let (Some(path), Some(old)) = (uninstall, registration::existing(&file, HEADER)?) {
        if old != plist(NAME, path) {
            return Err(CONFLICT.into());
        }
    }
    reconcile(NAME, &file, worker.map(|path| plist(NAME, path)))
}

pub(super) fn reconcile(
    label: &str,
    file: &std::path::Path,
    desired: Option<String>,
) -> Result<(), String> {
    let old = registration::existing(file, HEADER)?;
    if old.is_none() && desired.is_none() {
        return Ok(());
    }
    let domain = domain();
    let job = format!("{domain}/{label}");
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let state = launch(&["print", &job])?;
        if state.status.code() == Some(113) {
            break;
        }
        if !state.status.success() {
            return Err(HELP.into());
        }
        let description = String::from_utf8_lossy(&state.stdout);
        let path = format!("path = {}", file.to_str().ok_or(HELP)?);
        if old.is_none() || !description.lines().any(|l| l.trim() == path) {
            return Err(CONFLICT.into());
        }
        if old == desired {
            return Ok(());
        }
        // A bootout can terminate its job. Let the DB stop request take
        // effect and defer cleanup if an old worker is still shutting down.
        if !description
            .lines()
            .any(|line| line.trim().starts_with("pid = "))
        {
            if !launch(&["bootout", &job])?.status.success() {
                return Err(HELP.into());
            }
            break;
        }
        if Instant::now() >= deadline {
            return Err(
                "A worker is still closing. Reopen UAW after it finishes to update launchd.".into(),
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    registration::update(file, old.as_deref(), desired.as_deref())?;
    if desired.is_some()
        && (!launch(&["bootstrap", &domain, file.to_str().ok_or(HELP)?])?
            .status
            .success()
            || !launch(&["print", &job])?.status.success())
    {
        return Err(HELP.into());
    }
    Ok(())
}
