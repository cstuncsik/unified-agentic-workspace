use super::*;
use crate::engine::Profile;
use serde_json::{json, to_value};
use std::{
    fs,
    process::{Child, Command},
    time::{Duration, Instant},
};
use tempfile::{tempdir, TempDir};

fn raw(path: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .args([
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    )
}

fn fixture() -> (TempDir, Engine, Checkout) {
    let dir = tempdir().unwrap();
    let repo = dir.path().join("repo with spaces");
    fs::create_dir_all(&repo).unwrap();
    raw(&repo, &["init", "-b", "main"]);
    raw(&repo, &["config", "user.name", "Test"]);
    raw(&repo, &["config", "user.email", "test@uaw.local"]);
    fs::write(repo.join("guide"), "First\n").unwrap();
    fs::write(repo.join(".gitignore"), "*.cache\n").unwrap();
    raw(&repo, &["add", "."]);
    raw(&repo, &["commit", "-m", "first"]);
    let e = Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap();
    e.db.lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO conversations(id,updated_at) VALUES ('one','now'),('two','now');
        INSERT INTO projects(id,name,instructions) VALUES('project','Example','');",
        )
        .unwrap();
    let c = attach(&e, "one", repo.to_str().unwrap()).unwrap();
    (dir, e, c)
}

fn worktree(e: &Engine, source: &Checkout, name: &str) -> Checkout {
    let base = branches(source)
        .unwrap()
        .into_iter()
        .find(|b| b.name == "main")
        .unwrap();
    create(e, source, &base, name).unwrap()
}

#[test]
fn git_rejects_hard_linked_head_and_branch_logs() {
    let (dir, _e, c) = fixture();
    let outside = dir.path().join("unrelated");
    for log in ["logs/HEAD", "logs/refs/heads/main"] {
        let log = Path::new(&c.git_dir).join(log);
        let before = fs::read(&log).unwrap();
        fs::hard_link(&log, &outside).unwrap();
        assert!(git::git_command(&c).is_err());
        assert_eq!(fs::read(&outside).unwrap(), before);
        fs::remove_file(&outside).unwrap();
        assert!(git::git_command(&c).is_ok());
    }
}

#[test]
fn shared_attachments_do_not_confer_ownership_and_never_remove_files() {
    let (_dir, e, c) = fixture();
    let one = Scope::Chat("one".into());
    let two = Scope::Chat("two".into());
    let project = Scope::Project("project".into());
    let w = worktree(&e, &c, "local/experiment");
    assert_eq!(c.kind, "primary");
    assert_eq!(w.kind, "managed");
    assert_eq!(w.repository, c.repository);
    assert_ne!(w.identity, c.identity);
    assert_eq!(cleanup(&e, &c).unwrap_err(), PROTECTED);
    select(&e, &one, Some(&c.id), Some(&w)).unwrap();
    select(&e, &two, None, Some(&w)).unwrap();
    select(&e, &project, None, Some(&w)).unwrap();
    e.db.lock()
        .unwrap()
        .execute_batch("UPDATE conversations SET archived=1;")
        .unwrap();
    assert_eq!(cleanup(&e, &w).unwrap_err(), REFS);
    e.db.lock()
        .unwrap()
        .execute_batch("DELETE FROM projects; DELETE FROM conversations WHERE id='two';")
        .unwrap();
    assert_eq!(cleanup(&e, &w).unwrap_err(), REFS);
    select(&e, &one, Some(&w.id), None).unwrap();
    let p = Path::new(&w.path);
    assert!(p.join("guide").exists());
    let lease = lease::immediate(e.profile(), &w).unwrap();
    assert!(cleanup(&e, &w).is_err());
    drop(lease);
    for name in ["new", "ignored.cache", "guide"] {
        fs::write(p.join(name), "keep").unwrap();
        assert!(cleanup(&e, &w).is_err());
        assert_eq!(fs::read(p.join(name)).unwrap(), b"keep");
        fs::remove_file(p.join(name)).unwrap();
    }
    raw(p, &["restore", "guide"]);
    cleanup(&e, &w).unwrap();
    assert!(!p.exists());
    assert!(branches(&c)
        .unwrap()
        .iter()
        .any(|b| b.name == "local/experiment"));
}

#[test]
fn discover_user_checkout_and_import_detached_missing_moved_paths_without_reassigning_ownership() {
    let (dir, e, c) = fixture();
    let p = Path::new(&c.path);
    let user = dir.path().join("user");
    let moved = dir.path().join("moved");
    raw(
        p,
        &[
            "worktree",
            "add",
            "--detach",
            user.to_str().unwrap(),
            "HEAD",
        ],
    );
    let scope = Scope::Chat("one".into());
    let state = to_value(panel::load(&e, &scope, true, false).unwrap()).unwrap();
    let first = &state["entries"][0]["checkout"];
    assert_eq!(first["kind"], "user");
    assert_eq!(first["branch"], json!(null));
    let user_checkout = by_id(&e.db.lock().unwrap(), first["id"].as_str().unwrap()).unwrap();
    assert_eq!(cleanup(&e, &user_checkout).unwrap_err(), PROTECTED);
    select(&e, &scope, Some(&c.id), Some(&user_checkout)).unwrap();
    raw(
        p,
        &[
            "worktree",
            "move",
            user.to_str().unwrap(),
            moved.to_str().unwrap(),
        ],
    );
    assert!(snapshot(&user_checkout).is_err());
    let unavailable = to_value(panel::load(&e, &scope, true, false).unwrap()).unwrap();
    assert!(unavailable["warning"].is_string());
    assert_eq!(unavailable["selected"], user_checkout.id);
    let imported = attach(&e, "one", moved.to_str().unwrap()).unwrap();
    assert_eq!(imported.kind, "user");
    assert!(snapshot(&imported).is_ok());
    assert_eq!(imported.repository, c.repository);
    raw(p, &["branch", "unused"]);
    let branch = branches(&c)
        .unwrap()
        .into_iter()
        .find(|b| b.name == "unused")
        .unwrap();
    let existing = create(&e, &c, &branch, "unused").unwrap();
    assert_eq!(existing.branch.as_deref(), Some("unused"));
    assert!(create(&e, &c, &branch, "-f").is_err());
    assert!(create(&e, &c, &branch, "../x").is_err());
}

#[test]
fn invalid_and_temporary_scopes_cannot_attach_or_replace_the_selection() {
    let (_dir, e, c) = fixture();
    e.db.lock()
        .unwrap()
        .execute_batch("UPDATE conversations SET temporary=1 WHERE id='two'")
        .unwrap();
    let attach = || panel::Change::Attach {
        path: c.path.clone(),
    };
    assert!(panel::apply(&e, &Scope::Chat("two".into()), None, attach()).is_err());
    assert!(panel::apply(&e, &Scope::Chat("one".into()), None, panel::Change::Detach).is_err());
    assert_eq!(selected(&e.db.lock().unwrap(), "one").unwrap(), Some(c));
    assert!(selected(&e.db.lock().unwrap(), "two").unwrap().is_none());
}

#[test]
fn fingerprint_binds_actual_index_head_diff_and_untracked_bytes() {
    let (_dir, _e, c) = fixture();
    let root = Path::new(&c.path);
    let mut previous = snapshot(&c).unwrap();
    let mut check = || {
        let current = snapshot(&c).unwrap();
        assert_ne!(current, previous);
        assert_eq!(current, snapshot(&c).unwrap());
        previous = current;
    };
    for name in ["second", "third"] {
        fs::write(root.join("guide"), name).unwrap();
        check();
    }
    raw(root, &["add", "guide"]);
    check();
    raw(root, &["commit", "-m", "next"]);
    check();
    for text in ["same", "size"] {
        fs::write(root.join("untracked"), text).unwrap();
        check();
    }
    raw(root, &["checkout", "--detach", "HEAD"]);
    assert!(snapshot(&c).unwrap_err().contains("Branch changed"));
    let live = git::discover(&c.path).unwrap();
    assert_ne!(previous, snapshot(&live).unwrap());
}

#[cfg(unix)]
#[test]
fn hooks_filters_textconv_and_external_diffs_cannot_execute_during_inspection_or_creation() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, e, c) = fixture();
    let root = Path::new(&c.path);
    let trap = dir.path().join("trap");
    let marker = dir.path().join("forbidden");
    fs::write(&trap, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
    fs::set_permissions(&trap, fs::Permissions::from_mode(0o755)).unwrap();
    fs::copy(&trap, root.join(".git/hooks/post-checkout")).unwrap();
    for key in [
        "core.fsmonitor",
        "diff.external",
        "diff.x.textconv",
        "diff.x.command",
    ] {
        raw(root, &["config", key, trap.to_str().unwrap()]);
    }
    fs::write(
        root.join(".gitattributes"),
        "guide diff=x filter=untrusted\n",
    )
    .unwrap();
    fs::write(root.join("guide"), "modified\n").unwrap();
    let scope = Scope::Chat("one".into());
    let inspected = to_value(panel::load(&e, &scope, true, true).unwrap()).unwrap();
    assert!(inspected["inspection"]["patch"]
        .as_str()
        .unwrap()
        .contains("+modified"));
    snapshot(&c).unwrap();
    worktree(&e, &c, "no-hooks");
    raw(
        root,
        &["config", "filter.untrusted.clean", trap.to_str().unwrap()],
    );
    assert!(snapshot(&c).is_err());
    assert!(git_command(&c).is_err());
    assert!(!marker.exists());
}

fn observe(path: &Path) {
    let start = Instant::now();
    while !path.is_file() {
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "timed out waiting for fixture"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

// The same test executable runs as a separate, unprivileged worker. It
// shares the profile's writer namespace, never the desktop's connection.
#[test]
fn worker() {
    let Ok(dir) = std::env::var("UAW_WRITER_FIXTURE") else {
        return;
    };
    let root = Path::new(&dir);
    let profile = Profile::isolated(root).unwrap();
    let c = git::discover(root.join("alias").to_str().unwrap()).unwrap();
    let mode = std::env::var("UAW_WRITER_MODE").unwrap();
    let before = snapshot(&c).unwrap();
    let lease = acquire(
        &profile,
        &c,
        || root.join("cancel").exists(),
        || fs::write(root.join("waiting"), []).unwrap(),
    );
    if mode == "cancel" {
        assert!(lease.is_err());
        return;
    }
    let _lease = lease.unwrap();
    fs::write(root.join("owned"), []).unwrap();
    if mode == "crash" {
        std::process::exit(40)
    }
    if mode == "stale" {
        assert_ne!(before, snapshot(&c).unwrap());
        return;
    }
    fs::write(Path::new(&c.path).join("guide"), "child").unwrap();
}

#[cfg(unix)]
fn launch(dir: &TempDir, mode: &str) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "checkouts::tests::worker"])
        .env("UAW_WRITER_FIXTURE", dir.path())
        .env("UAW_WRITER_MODE", mode)
        .spawn()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn parent_yields_before_waiting_and_aliases_queue_across_processes() {
    for mode in ["cancel", "stale", "handoff"] {
        let (dir, e, c) = fixture();
        std::os::unix::fs::symlink(&c.path, dir.path().join("alias")).unwrap();
        let independent = worktree(&e, &c, "other");
        let lease = lease::immediate(e.profile(), &c).unwrap();
        let mut child = launch(&dir, mode);
        observe(&dir.path().join("waiting"));
        let _parallel = lease::immediate(e.profile(), &independent).unwrap();
        let target = Path::new(&c.path).join("guide");
        assert_eq!(fs::read(&target).unwrap(), b"First\n");
        match mode {
            "cancel" => fs::write(dir.path().join("cancel"), []).unwrap(),
            "stale" => fs::write(&target, "external").unwrap(),
            _ => {}
        }
        drop(lease);
        assert!(child.wait().unwrap().success());
        let expected = match mode {
            "cancel" => "First\n",
            "stale" => "external",
            _ => "child",
        };
        assert_eq!(fs::read_to_string(&target).unwrap(), expected);
        assert_eq!(dir.path().join("owned").exists(), mode != "cancel");
    }
}

#[cfg(unix)]
#[test]
fn abrupt_exit_and_unconfirmed_stop_both_require_fresh_explicit_recovery() {
    let (dir, e, c) = fixture();
    std::os::unix::fs::symlink(&c.path, dir.path().join("alias")).unwrap();
    let mut child = launch(&dir, "crash");
    assert_eq!(child.wait().unwrap().code(), Some(40));
    let profile = e.profile();
    let challenge = || {
        let status = to_value(lease::ownership(profile, &c).unwrap()).unwrap();
        status["recovery"].as_str().unwrap().to_owned()
    };
    let old = challenge();
    assert!(lease::immediate(profile, &c).is_err());
    lease::recover(&e, &c, &old).unwrap();
    let held = lease::immediate(profile, &c).unwrap();
    held.quarantine();
    assert!(lease::recover(&e, &c, &old).is_err());
    drop(held);
    assert!(lease::recover(&e, &c, &old).is_err());
    lease::recover(&e, &c, &challenge()).unwrap();
    lease::immediate(profile, &c).unwrap();
}

#[test]
fn cleanup_rejects_hidden_index_entries_submodules_and_live_alternate_jobs() {
    let (_dir, e, c) = fixture();
    let w = worktree(&e, &c, "protected");
    let root = Path::new(&w.path);
    raw(root, &["update-index", "--assume-unchanged", "guide"]);
    fs::write(root.join("guide"), "invisible edit").unwrap();
    assert!(cleanup(&e, &w).unwrap_err().contains("hidden index"));
    assert_eq!(fs::read(root.join("guide")).unwrap(), b"invisible edit");
    raw(root, &["update-index", "--no-assume-unchanged", "guide"]);
    raw(root, &["restore", "guide"]);
    let head = git(&w, &["rev-parse", "HEAD"]).unwrap();
    raw(
        root,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            "160000",
            head.trim(),
            "vendor",
        ],
    );
    assert!(cleanup(&e, &w).unwrap_err().contains("Submodules"));
    raw(root, &["rm", "--cached", "vendor"]);
    e.db.lock()
        .unwrap()
        .execute(
            "INSERT INTO runs(id,conversation_id,destination,context,status,usage,created_at,tools)
      VALUES ('active','one','{}','[]','pending','{}','now',json_object('alternate',?1))",
            [&w.id],
        )
        .unwrap();
    assert_eq!(cleanup(&e, &w).unwrap_err(), REFS);
    let base = branches(&c)
        .unwrap()
        .into_iter()
        .find(|b| b.name == "main")
        .unwrap();
    let change = panel::Change::Create {
        base,
        name: "should-not-create".into(),
    };
    assert_eq!(
        panel::apply(&e, &Scope::Chat("one".into()), Some(&c.id), change).unwrap_err(),
        BUSY
    );
    assert!(!branches(&c)
        .unwrap()
        .iter()
        .any(|b| b.name == "should-not-create"));
}

#[test]
fn registry_excludes_conflicts_and_interrupted_removal_can_be_recovered_without_replay() {
    let (_dir, e, c) = fixture();
    let w = worktree(&e, &c, "safe");
    let registry = lease::registry(e.profile(), &c).unwrap();
    assert!(cleanup(&e, &w).is_err());
    let writer = lease::immediate(e.profile(), &w).unwrap();
    drop(registry);
    writer.quarantine();
    e.db.lock()
        .unwrap()
        .execute("UPDATE checkouts SET retiring=1 WHERE id=?1", [&w.id])
        .unwrap();
    drop(writer);
    assert!(by_id(&e.db.lock().unwrap(), &w.id).is_err());
    let challenge = to_value(lease::ownership(e.profile(), &w).unwrap()).unwrap();
    lease::recover(&e, &w, challenge["recovery"].as_str().unwrap()).unwrap();
    assert!(Path::new(&w.path).join("guide").is_file());
    assert_eq!(by_id(&e.db.lock().unwrap(), &w.id).unwrap(), w);
    assert!(branches(&c).unwrap().iter().any(|b| b.name == "safe"));
}

#[test]
fn diff_shows_opposing_index_and_working_changes_and_the_live_branch() {
    let (_dir, e, c) = fixture();
    let root = Path::new(&c.path);
    raw(root, &["switch", "-c", "alternative"]);
    fs::write(root.join("guide"), "Stage this\n").unwrap();
    raw(root, &["add", "guide"]);
    fs::write(root.join("guide"), "First\n").unwrap();
    let scope = Scope::Chat("one".into());
    let data = to_value(panel::load(&e, &scope, true, true).unwrap()).unwrap();
    let patch = data["inspection"]["patch"].as_str().unwrap();
    assert!(patch.contains("+Stage this"));
    assert!(patch.contains("-Stage this"));
    assert_eq!(data["entries"][0]["checkout"]["branch"], "alternative");
    assert!(snapshot(&c).is_err());
}

#[cfg(unix)]
#[test]
fn symlinked_metadata_an_unsafe_include_and_profile_ancestors_are_blocked() {
    use std::os::unix::fs::symlink;
    let (dir, e, c) = fixture();
    let root = Path::new(&c.path);
    let index = root.join(".git/index");
    let other = dir.path().join("outside-index");
    fs::rename(&index, &other).unwrap();
    symlink(&other, &index).unwrap();
    assert!(git_command(&c).is_err());
    fs::remove_file(&index).unwrap();
    fs::rename(&other, &index).unwrap();
    let include = dir.path().join("invalid-include");
    fs::write(&include, "[deliberately malformed config").unwrap();
    raw(root, &["config", "include.path", include.to_str().unwrap()]);
    // A generic Git failure here would mean that Git read the include.
    assert!(git_command(&c)
        .unwrap_err()
        .contains("configuration includes"));
    raw(dir.path(), &["init", "-b", "main"]);
    let error = attach(&e, "two", dir.path().to_str().unwrap()).unwrap_err();
    assert!(error.contains("UAW profile"));
}
