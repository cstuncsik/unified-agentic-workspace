//! A per-checkout OS lock plus a durable uncertainty marker. The lock
//! serializes GUI and worker processes. A crash drops the lock but never
//! proves that an inherited process tree has stopped. Only a confirmed
//! normal exit clears the marker automatically.
use super::{git, Checkout};
use crate::engine::Profile;
use crate::util::new_id;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File, TryLockError};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const ERROR: &str = "Could not verify writer ownership. Check local profile storage.";
const STALE: &str = "A previous writer may still be active. Review recovery in the Git panel.";
const BUSY: &str = "A writer is using this checkout. Wait for it to finish.";

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct Ownership {
    busy: bool,
    recovery: Option<String>,
}

// A concurrent fork can inherit even a close-on-exec file description
// until exec completes. Explicitly unlock on *all* exit paths, including
// status probes, stale markers, cancellation and recovery.
pub(super) struct Locked(File);

impl Drop for Locked {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(crate) struct Lease {
    file: Locked,
    uncertain: AtomicBool,
}

impl Lease {
    pub(crate) fn quarantine(&self) {
        self.uncertain.store(true, Ordering::Release);
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if !std::thread::panicking() && !self.uncertain.load(Ordering::Acquire) {
            let _ = self.file.0.set_len(0).and_then(|_| self.file.0.sync_data());
        }
    }
}

fn file(profile: &Profile, identity: &str) -> Result<File, String> {
    let dir = profile.database().with_file_name("writers");
    fs::create_dir_all(&dir).map_err(|_| ERROR)?;
    if !fs::symlink_metadata(&dir).map_err(|_| ERROR)?.is_dir() {
        return Err(ERROR.into());
    }
    // The checkout identity includes canonical root and Git directory
    // filesystem IDs and follows aliases and same-volume worktree moves.
    let key = Sha256::digest(identity.as_bytes());
    let path = dir.join(format!("{key:x}.lock"));
    let mut open = File::options();
    open.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = open.open(&path).map_err(|_| ERROR)?;
    let meta = fs::symlink_metadata(path).map_err(|_| ERROR)?;
    if !meta.is_file() {
        return Err(ERROR.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(ERROR.into());
        }
    }
    Ok(file)
}

fn available(file: &File) -> Result<bool, String> {
    match file.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(_)) => Err(ERROR.into()),
    }
}

// Opaque challenge binds confirmation to one specific interrupted job.
fn challenge(file: &File) -> Result<Option<String>, String> {
    if file.metadata().map_err(|_| ERROR)?.len() == 0 {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    file.take(128).read_to_end(&mut bytes).map_err(|_| ERROR)?;
    Ok(Some(format!("{:x}", Sha256::digest(bytes))))
}

pub(super) fn ownership(profile: &Profile, c: &Checkout) -> Result<Ownership, String> {
    let file = file(profile, &c.identity)?;
    let busy = !available(&file)?;
    let recovery = if busy {
        None
    } else {
        challenge(&Locked(file).0)?
    };
    Ok(Ownership { busy, recovery })
}

pub(super) fn recover(e: &crate::engine::Engine, c: &Checkout, token: &str) -> Result<(), String> {
    let profile = e.profile();
    let file = file(profile, &c.identity)?;
    if !available(&file)? {
        return Err(BUSY.into());
    }
    let lock = Locked(file);
    let file = &lock.0;
    if challenge(file)?.as_deref() != Some(token) {
        return Err("Ownership changed. Refresh before recovery.".into());
    }
    // An interrupted removal can leave the checkout temporarily
    // unselectable. Restore the reference only, never resume deletion.
    let db = e.db.lock().map_err(|_| ERROR)?;
    db.execute(
        "UPDATE checkouts SET retiring=0 WHERE id=?1 AND retiring=1",
        [&c.id],
    )
    .map_err(super::sql)?;
    file.set_len(0)
        .and_then(|_| file.sync_data())
        .map_err(|_| ERROR.into())
}

pub(crate) fn acquire(
    profile: &Profile,
    c: &Checkout,
    cancel: impl Fn() -> bool,
    waiting: impl FnOnce(),
) -> Result<Lease, String> {
    let file = file(profile, &c.identity)?;
    let mut waiting = Some(waiting);
    loop {
        if cancel() {
            return Err("Writer request cancelled.".into());
        }
        if available(&file)? {
            break;
        }
        if let Some(f) = waiting.take() {
            f()
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut lock = Locked(file);
    if challenge(&lock.0)?.is_some() {
        return Err(STALE.into());
    }
    git::validate(c)?;
    if cancel() {
        return Err("Writer request cancelled.".into());
    }
    lock.0
        .write_all(new_id().as_bytes())
        .and_then(|_| lock.0.sync_data())
        .map_err(|_| ERROR)?;
    Ok(Lease {
        file: lock,
        uncertain: AtomicBool::new(false),
    })
}

pub(super) fn immediate(profile: &Profile, c: &Checkout) -> Result<Lease, String> {
    let busy = std::cell::Cell::new(false);
    acquire(profile, c, || busy.get(), || busy.set(true)).map_err(|e| {
        if busy.get() {
            BUSY.into()
        } else {
            e
        }
    })
}

// Git's worktree registry and branch namespace are shared. Serialize
// registration/removal only, without excluding work in sibling checkouts.
pub(super) fn registry(profile: &Profile, c: &Checkout) -> Result<Locked, String> {
    let file = file(profile, &format!("registry:{}", c.repository))?;
    if available(&file)? {
        Ok(Locked(file))
    } else {
        Err("Another worktree change is in progress. Refresh and try again.".into())
    }
}
