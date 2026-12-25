//! Native application state shared by desktop and future worker entry points.
//! Resolving a profile does no I/O and does not require a Tauri context.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::Connection;

use crate::db;
use crate::services::config::{self, Config, EditConfig, TerminalConfig};
use crate::services::keystore::OsKeyStore;
pub use crate::services::keystore::{KeyStore, KeyStoreError, SERVICE as KEYCHAIN_SERVICE};

const APP_IDENTIFIER: &str = "io.n8n.uaw";

/// All paths are derived from a single root. In particular, the old per-file
/// environment overrides must never point a new process at 0.1 data.
#[derive(Clone)]
pub struct Profile {
    root: PathBuf,
    #[cfg(any(debug_assertions, test))]
    isolated: bool,
}

impl Profile {
    pub fn resolve() -> io::Result<Self> {
        #[cfg(debug_assertions)]
        if let Some(dir) = std::env::var_os("UAW_TEST_DATA_DIR") {
            return Self::isolated(dir);
        }

        // Same platform directory and identifier as Tauri's app_data_dir().
        let data = dirs::data_dir()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing app data directory"))?;
        Self::under(data.join(APP_IDENTIFIER))
    }

    fn under(app_data: impl AsRef<Path>) -> io::Result<Self> {
        let app_data = app_data.as_ref();
        if !app_data.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected an absolute app data path",
            ));
        }
        Ok(Self {
            root: app_data.join("v1"),
            #[cfg(any(debug_assertions, test))]
            isolated: false,
        })
    }

    /// Test profiles use a disposable file store. A release build cannot
    /// override the root or select a plaintext credential backend.
    #[cfg(any(debug_assertions, test))]
    pub fn isolated(app_data: impl AsRef<Path>) -> io::Result<Self> {
        let mut profile = Self::under(app_data)?;
        profile.isolated = true;
        Ok(profile)
    }

    pub(crate) fn is_isolated(&self) -> bool {
        #[cfg(any(debug_assertions, test))]
        {
            self.isolated
        }
        #[cfg(not(any(debug_assertions, test)))]
        {
            false
        }
    }

    fn open_lock(&self, name: &str, create: bool) -> io::Result<fs::File> {
        // A worker takes the update lock before preparing any profile files.
        // Reject an aliased v1 directory before creating the lock as well.
        if !fs::symlink_metadata(&self.root)?.is_dir() {
            return Err(io::Error::other("Expected a profile directory."));
        }
        let mut options = fs::File::options();
        options
            .read(true)
            .write(true)
            .create(create)
            .truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
            options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let file = options.open(self.root.join(name))?;
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("Expected a regular lock file."));
        }
        Ok(file)
    }

    // Multiple workers may overlap. The updater needs exclusive access
    // only during package replacement, never while fetching a release.
    pub(crate) fn worker_gate(&self, exclusive: bool) -> io::Result<fs::File> {
        let gate = self.open_lock("update.lock", true)?;
        if exclusive {
            gate.try_lock()?
        } else {
            gate.try_lock_shared()?
        }
        Ok(gate)
    }

    pub fn database(&self) -> PathBuf {
        self.root.join("chat.sqlite")
    }

    pub fn config(&self) -> PathBuf {
        self.root.join("config.json")
    }

    pub fn transcripts(&self) -> PathBuf {
        self.root.join("transcripts")
    }

    pub fn worktrees(&self) -> PathBuf {
        self.root.join("worktrees")
    }

    pub fn attachments(&self) -> PathBuf {
        self.root.join("attachments")
    }

    /// Called on demand. Opening the engine never consults the OS keychain.
    pub fn keystore(&self) -> Box<dyn KeyStore> {
        #[cfg(any(debug_assertions, test))]
        if self.isolated {
            use crate::services::keystore::FileKeyStore;
            return Box::new(FileKeyStore::new(self.root.join("keystore")));
        }
        Box::new(OsKeyStore::new())
    }

    fn prepare(&mut self) -> io::Result<()> {
        for dir in [
            &self.root,
            &self.transcripts(),
            &self.worktrees(),
            &self.attachments(),
        ] {
            fs::create_dir_all(dir)?;
            if !fs::symlink_metadata(dir)?.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "expected a profile directory, not a link",
                ));
            }
        }
        // SQLite NOFOLLOW also rejects links in ancestor paths. Resolve system
        // aliases such as macOS /var only after checking our own directories.
        #[cfg(unix)]
        {
            self.root = self.root.canonicalize()?;
        }
        Ok(())
    }
}

// Explicitly unlock on a normal shutdown. On Unix a concurrent fork can
// hold the file description until exec, even when O_CLOEXEC is set.
struct DesktopWriter(fs::File);

impl Drop for DesktopWriter {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub struct Engine {
    profile: Profile,
    pub(crate) db: std::sync::Arc<Mutex<Connection>>,
    pub(crate) accounts_lock: Mutex<()>,
    pub(crate) active: crate::chat::ActiveRuns,
    pub(crate) file_permits: tokio::sync::Semaphore,
    pub(crate) agents: crate::agents::Registry,
    _writer: Option<DesktopWriter>,
    pub(crate) scheduler_status: Mutex<crate::automation::Registration>,
}

impl Engine {
    pub fn open(mut profile: Profile) -> Result<Self, Box<dyn std::error::Error>> {
        profile.prepare()?;
        // The desktop owns interactive turns, file processing and drafts.
        let writer = profile.open_lock("desktop.lock", true)?;
        writer
            .try_lock()
            .map_err(|_| "This UAW profile is already open.")?;
        Self::connect(profile, Some(DesktopWriter(writer)))
    }

    pub(crate) fn worker(mut profile: Profile) -> Result<Self, Box<dyn std::error::Error>> {
        profile.prepare()?;
        Self::connect(profile, None)
    }

    // Only a crashed desktop can leave an interactive turn blocking a
    // background append with no owner. Never recover live desktop imports.
    pub(crate) fn recover_idle_desktop(&self) -> Result<(), String> {
        let mut db = self.connection()?;
        if !db.query_row("SELECT EXISTS(SELECT 1 FROM runs WHERE occurrence IS NULL AND status IN ('pending','streaming'))",[],|r|r.get::<_,bool>(0)).unwrap_or(false) {
            return Ok(())
        }
        if let Ok(lock) = self.profile.open_lock("desktop.lock", false) {
            if lock.try_lock().is_ok() {
                let _guard = DesktopWriter(lock);
                crate::chat::recover(&mut db)
                    .map_err(|_| "Could not recover interrupted chats.")?;
            }
        }
        Ok(())
    }

    pub(crate) fn headless(&self) -> bool {
        self._writer.is_none()
    }

    fn connect(
        profile: Profile,
        writer: Option<DesktopWriter>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let mut db = db::open(&profile.database())?;
        if writer.is_some() {
            crate::chat::recover(&mut db)?;
        }
        crate::automation::recover(&profile, &mut db)?;
        Ok(Self {
            profile,
            db: std::sync::Arc::new(Mutex::new(db)),
            accounts_lock: Mutex::new(()),
            active: Default::default(),
            file_permits: tokio::sync::Semaphore::new(2),
            agents: Default::default(),
            _writer: writer,
            scheduler_status: Mutex::default(),
        })
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub(crate) fn read_config(&self) -> (Config, Option<String>) {
        config::read_config_at(&self.profile.config())
    }

    pub(crate) fn save_config(&self, edits: &EditConfig) -> Result<TerminalConfig, String> {
        let previous = self.read_config().0.agents;
        let saved = config::save_at(&self.profile.config(), edits)?;
        if self.read_config().0.agents != previous {
            self.agents.invalidate();
            self.connection()?
                .execute("UPDATE local_profile SET policy=policy+1", [])
                .map_err(|_| "Reopen UAW to restore coding permissions.")?;
        }
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{event, project, workspace};
    use tempfile::tempdir;

    #[test]
    fn profile_and_credential_namespaces_are_distinct_from_legacy() {
        let desktop: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(desktop["identifier"], APP_IDENTIFIER);
        assert_eq!(KEYCHAIN_SERVICE, format!("{APP_IDENTIFIER}.v1"));
        assert!(Profile::isolated("relative").is_err());

        let dir = tempdir().unwrap();
        let profile = Profile::isolated(dir.path()).unwrap();
        let v1 = dir.path().join("v1");
        assert_eq!(profile.database(), v1.join("chat.sqlite"));
        assert_eq!(profile.config(), v1.join("config.json"));
        assert_eq!(profile.worktrees(), v1.join("worktrees"));
        assert_eq!(profile.transcripts(), v1.join("transcripts"));
        assert_eq!(profile.attachments(), v1.join("attachments"));
        assert!(!v1.exists());
    }

    #[test]
    fn settings_and_restart_leave_populated_legacy_profile_untouched() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let legacy_db = root.join("uaw.sqlite");
        let marker = root.join("check-ran");
        {
            let mut db = Connection::open(&legacy_db).unwrap();
            db::run_migrations(&mut db).unwrap();
            let ws = workspace::create(&db, "Legacy", "code").unwrap();
            let old = project::create(&db, &ws.id, "Existing", "code").unwrap();
            let check = format!("echo ran > \"{}\"", marker.display());
            let settings = project::merge_test_command("{}", Some(&check));
            project::update_settings_json(&db, &old.id, &settings).unwrap();
            event::create(
                &db,
                "done",
                &ws.id,
                "agent.exited",
                r#"{"status":"exited"}"#,
            )
            .unwrap();
        }
        let before = fs::read(&legacy_db).unwrap();
        let legacy_config = br#"{"terminal":{"fontSize":33}}"#;
        fs::write(root.join("config.json"), legacy_config).unwrap();
        let old_dirs = ["worktrees", "transcripts", "keystore"];
        for name in old_dirs {
            fs::create_dir(root.join(name)).unwrap();
            fs::write(root.join(name).join("fixture"), b"preserve").unwrap();
        }

        let launch = || Engine::open(Profile::isolated(root).unwrap()).unwrap();
        {
            let engine = launch();
            assert_eq!(
                engine.read_config().0.terminal.font_size,
                config::DEFAULT_FONT_SIZE
            );
            let edits = serde_json::from_str(
                r#"{"fontSize":15,"agents":{"codex":{"bin":"tool","args":["--test"]}}}"#,
            )
            .unwrap();
            engine.save_config(&edits).unwrap();
        }
        let engine = launch();
        let (cfg, warning) = engine.read_config();
        assert!(warning.is_none());
        assert_eq!(cfg.terminal.font_size, 15);
        assert_eq!(cfg.agents["codex"].bin.as_deref(), Some("tool"));
        assert_eq!(cfg.agents["codex"].args, ["--test"]);
        assert!(!marker.exists());
        assert_eq!(fs::read(&legacy_db).unwrap(), before);
        assert_eq!(fs::read(root.join("config.json")).unwrap(), legacy_config);
        for name in old_dirs {
            assert_eq!(
                fs::read(root.join(name).join("fixture")).unwrap(),
                b"preserve"
            );
            assert_eq!(fs::read_dir(root.join(name)).unwrap().count(), 1);
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_to_legacy_storage() {
        use std::os::unix::fs::symlink;

        let dir = tempdir().unwrap();
        let profile = || Profile::isolated(dir.path()).unwrap();
        symlink(dir.path(), &profile().root).unwrap();
        assert!(profile().worker_gate(false).is_err());
        assert!(!dir.path().join("update.lock").exists());
        assert!(Engine::open(profile()).is_err());
        fs::remove_file(&profile().root).unwrap();

        profile().prepare().unwrap();
        let original = dir.path().join("uaw.sqlite");
        fs::write(&original, []).unwrap();
        symlink(&original, profile().root.join("update.lock")).unwrap();
        assert!(profile().worker_gate(true).is_err());
        symlink(&original, profile().database()).unwrap();
        assert!(Engine::open(profile()).is_err());
        assert_eq!(fs::metadata(&original).unwrap().len(), 0);
    }
}
