//! One per-user timer for the installed application. Only the worker opens
//! schedules, never the scheduler. Registration runs outside DB transactions.
use crate::engine::Profile;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
#[path = "scheduler/linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "scheduler/macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "scheduler/windows.rs"]
mod platform;
#[cfg(all(test, debug_assertions))]
mod tests;

#[cfg(unix)]
const NAME: &str = "io.n8n.uaw.v1.wake";
const PATH_ERROR: &str = "Move UAW to a permanent local installation and reopen it.";
#[cfg(unix)]
const CONFLICT: &str =
    "A different job uses UAW’s scheduler name. Check per-user jobs before retrying.";

pub fn reconcile(profile: &Profile, enabled: bool) -> Result<String, String> {
    if profile.is_isolated() {
        return if enabled {
            Err("OS scheduling is off for this isolated profile. Run now still works.".into())
        } else {
            Ok("Background scheduling off".into())
        };
    }
    let path = if enabled { Some(executable()?) } else { None };
    platform::configure(path.as_deref())?;
    Ok(if enabled {
        format!("{} · Checks every minute while signed in", platform::LABEL)
    } else {
        "Background scheduling off".into()
    })
}

// An old installer must not unregister the job of an app that was moved.
// Only normal in-app reconciliation can migrate an owned job to a new path.
pub fn remove_installed(profile: &Profile) -> Result<(), String> {
    if profile.is_isolated() {
        return Ok(());
    }
    platform::remove_installed(&executable()?)
}

fn executable() -> Result<String, String> {
    let path = std::env::current_exe().map_err(|_| PATH_ERROR)?;
    #[cfg(target_os = "linux")]
    let path = {
        // The AppImage mount disappears when the UI quits.
        match (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR")) {
            (Some(image), Some(root)) => {
                // Never install an arbitrary executable supplied by the
                // environment of an ordinary unpacked application.
                let mount = std::path::Path::new(&root);
                if !path.starts_with(mount)
                    || mount.parent() != Some(std::env::temp_dir().as_path())
                    || !mount
                        .file_name()
                        .is_some_and(|s| s.as_encoded_bytes().starts_with(b".mount_"))
                {
                    return Err(PATH_ERROR.into());
                }
                image.into()
            }
            (None, None) => path,
            _ => return Err(PATH_ERROR.into()),
        }
    };
    if !path.is_absolute() || !path.is_file() {
        return Err(PATH_ERROR.into());
    }
    let value = path.to_str().ok_or(PATH_ERROR)?;
    if value.chars().any(char::is_control) || value.contains("/AppTranslocation/") {
        return Err(PATH_ERROR.into());
    }
    Ok(value.to_owned())
}

// Run only fixed, native scheduler utilities. Never pass through scheduler
// diagnostics since they can include usernames, paths or job environments.
fn run(mut cmd: Command) -> Result<Output, String> {
    // Windows consumes only the exit code. Never let PowerShell block
    // the scheduler while writing to an unread pipe.
    #[cfg(windows)]
    cmd.stdout(Stdio::null());
    #[cfg(unix)]
    cmd.stdout(Stdio::piped());
    let mut child = cmd
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| platform::HELP)?;
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().map_err(|_| platform::HELP.into()),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(platform::HELP.into());
            }
        }
    }
}

#[cfg(unix)]
mod registration {
    use super::{platform, CONFLICT};
    use std::fs;
    use std::io::{ErrorKind, Write};
    use std::path::Path;

    pub(super) fn existing(path: &Path, prefix: &str) -> Result<Option<String>, String> {
        let metadata = match fs::symlink_metadata(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            result => result.map_err(|_| platform::HELP)?,
        };
        if !metadata.is_file() || metadata.len() > 16 * 1024 {
            return Err(CONFLICT.into());
        }
        let old = fs::read_to_string(path).map_err(|_| platform::HELP)?;
        if !old.starts_with(prefix) {
            return Err(CONFLICT.into());
        }
        Ok(Some(old))
    }

    // Atomic publication, with create-new semantics on first install.
    pub(super) fn update(path: &Path, old: Option<&str>, new: Option<&str>) -> Result<(), String> {
        if old == new {
            return Ok(());
        }
        // Never replace or delete a changed registration after an OS call.
        if old.is_some() && existing(path, "")?.as_deref() != old {
            return Err(CONFLICT.into());
        }
        let Some(content) = new else {
            return fs::remove_file(path).map_err(|_| platform::HELP.into());
        };
        let dir = path.parent().ok_or(platform::HELP)?;
        fs::create_dir_all(dir).map_err(|_| platform::HELP)?;
        let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| platform::HELP)?;
        file.write_all(content.as_bytes())
            .map_err(|_| platform::HELP)?;
        if old.is_some() {
            file.persist(path)
        } else {
            file.persist_noclobber(path)
        }
        .map(|_| ())
        .map_err(|_| platform::HELP.into())
    }
}
