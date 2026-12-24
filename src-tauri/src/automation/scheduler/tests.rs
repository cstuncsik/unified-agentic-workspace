use super::*;
use crate::engine::Engine;
use std::path::Path;

#[test]
fn a_disposable_profile_never_installs_or_removes_real_jobs() {
    let root = tempfile::tempdir().unwrap();
    let profile = Profile::isolated(root.path()).unwrap();
    assert!(reconcile(&profile, true).is_err());
    assert!(reconcile(&profile, false).is_ok());
    assert!(remove_installed(&profile).is_ok());
    assert_eq!(root.path().read_dir().unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn replaces_an_owned_file_after_a_move_and_refuses_other_files_and_links() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("wake");
    let prefix = "UAW:";
    let before = "UAW: /old/uaw";
    let after = "UAW: /new/uaw";
    let current = || registration::existing(&path, prefix);
    assert_eq!(current().unwrap(), None);
    registration::update(&path, None, Some(before)).unwrap();
    assert!(registration::update(&path, None, Some(after)).is_err());
    assert_eq!(current().unwrap().as_deref(), Some(before));
    registration::update(&path, Some(before), Some(after)).unwrap();
    assert_eq!(current().unwrap().as_deref(), Some(after));
    assert!(registration::update(&path, Some(before), None).is_err());
    assert!(registration::update(&path, Some(before), Some("changed")).is_err());
    assert_eq!(current().unwrap().as_deref(), Some(after));
    registration::update(&path, Some(after), None).unwrap();
    assert!(!path.exists());
    std::fs::write(&path, "unrelated").unwrap();
    assert!(current().is_err());
    let alias = root.path().join("alias");
    std::os::unix::fs::symlink(&path, &alias).unwrap();
    assert!(registration::existing(&alias, "unrelated").is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn launchd_escapes_xml_and_keeps_a_single_argument() {
    let job = platform::plist(NAME, "/Applications/A & B/<uaw>");
    assert!(job.contains(
        "/Applications/A &amp; B/&lt;uaw&gt;</string><string>--run-due</string></array>"
    ));
    assert!(!job.contains("EnvironmentVariables"));
}

#[cfg(target_os = "linux")]
#[test]
fn systemd_escapes_specifiers_and_disables_variable_expansion() {
    let unit = platform::service("/home/U A W/${test}%h\"");
    assert!(unit.contains("ExecStart=\":/home/U A W/${test}%%h\\\"\" --run-due\n"));
}

#[cfg(unix)]
fn assert_quit() {
    let status = Command::new("pgrep")
        .args(["-i", "-x", "uaw"])
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(1), "Quit UAW before this probe");
}

#[cfg(target_os = "macos")]
fn wake(label: &str, worker: &Path, root: &Path, wait: impl FnOnce()) {
    use platform::{domain, launch, plist, reconcile, xml};
    let domain = domain();
    let job = format!("{domain}/{label}");
    let file = root.canonicalize().unwrap().join("wake.plist");
    // Use the production executable/argument encoding, a single invocation
    // and an explicit isolated profile. No plist is installed at login.
    let content = plist(label, worker.to_str().unwrap()).replace(
        "<key>RunAtLoad</key><true/>",
        &format!("<key>EnvironmentVariables</key><dict><key>UAW_TEST_DATA_DIR</key><string>{}</string></dict><key>LaunchOnlyOnce</key><true/>",
            xml(root.to_str().unwrap())),
    ).replace("<integer>60</integer>","<integer>3</integer>");
    assert_eq!(launch(&["print", &job]).unwrap().status.code(), Some(113));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        reconcile(label, &file, Some(content.clone())).unwrap();
        reconcile(label, &file, Some(content)).unwrap();
        wait();
        // The worker writes the result before returning to launchd.
        let deadline = Instant::now() + Duration::from_secs(5);
        while launch(&["print", &job]).unwrap().status.success() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
    }));
    let removed = reconcile(label, &file, None);
    if removed.is_err() {
        let _ = launch(&["bootout", &job]);
    }
    assert_eq!(launch(&["print", &job]).unwrap().status.code(), Some(113));
    removed.unwrap();
    assert!(!file.exists());
    if let Err(failure) = outcome {
        std::panic::resume_unwind(failure);
    }
}

#[cfg(target_os = "linux")]
fn wake(label: &str, worker: &Path, root: &Path, wait: impl FnOnce()) {
    let units = [format!("{label}.timer"), format!("{label}.service")];
    let exists = |unit: &str| {
        let output = Command::new("systemctl")
            .args([
                "--user",
                "list-units",
                "--all",
                "--plain",
                "--no-legend",
                unit,
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "No systemd user bus");
        !output.stdout.is_empty()
    };
    assert!(!units.iter().any(|unit| exists(unit)));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        assert!(Command::new("systemd-run")
            .args([
                "--user",
                "--collect",
                "--on-active=2s",
                "--timer-property=AccuracySec=1s",
                "--timer-property=RemainAfterElapse=false"
            ])
            .arg(format!("--unit={label}"))
            .arg(format!("--setenv=UAW_TEST_DATA_DIR={}", root.display()))
            .arg(worker)
            .arg("--run-due")
            .status()
            .unwrap()
            .success());
        wait();
    }));
    for unit in units {
        if exists(&unit) {
            let _ = Command::new("systemctl")
                .args(["--user", "stop", &unit])
                .status();
        }
        assert!(!exists(&unit));
    }
    if let Err(failure) = outcome {
        std::panic::resume_unwind(failure);
    }
}

#[cfg(windows)]
fn wake(label: &str, worker: &Path, root: &Path, wait: impl FnOnce()) {
    // Task Scheduler cannot set a per-task environment variable. This
    // one-off test wrapper supplies the debug-only profile to the binary.
    let probe = include_str!("../../../../scripts/feasibility/scheduled-worker.ps1");
    let result = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", probe])
        .env("UAW_PROBE_NAME", label)
        .env("UAW_PROBE_WORKER", worker)
        .env("UAW_PROBE_ROOT", root)
        .status()
        .unwrap();
    assert!(result.success());
    wait();
}

/// Run only in a signed-in test session after building the debug binary.
/// This test creates a short-lived per-user job and verifies its removal.
#[test]
#[ignore = "requires a signed-in user session and a debug worker"]
fn real_os_wake() {
    #[cfg(unix)]
    assert_quit();
    let test = std::env::current_exe().unwrap();
    let debug = test
        .ancestors()
        .find(|path| path.file_name().is_some_and(|name| name == "debug"))
        .unwrap();
    let worker = debug.join(format!("uaw{}", std::env::consts::EXE_SUFFIX));
    assert!(worker.is_file(), "First run cargo build --locked --bin uaw");
    let label = format!("io.n8n.uaw.probe.{}", crate::util::new_id());
    let root = tempfile::tempdir().unwrap();
    let profile = Profile::isolated(root.path()).unwrap();
    let (endpoint, request) = crate::providers::fixture(
        200,
        "data: {\"choices\":[{\"delta\":{\"content\":\"Briefing ready\"}}]}\n\ndata: [DONE]\n\n",
    );
    let engine = Engine::open(profile.clone()).unwrap();
    let id = crate::automation::tests::seed(&engine, &endpoint);
    drop(engine);

    wake(&label, &worker, root.path(), || {
        let deadline = Instant::now() + Duration::from_secs(45);
        let db = rusqlite::Connection::open(profile.database()).unwrap();
        loop {
            if let Ok((status, output)) = db.query_row(
                "SELECT status,output FROM occurrences WHERE schedule_id=?1 AND finished IS NOT NULL",
                [&id],
                |row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?))
            ) {
                assert_eq!(status,"completed");
                assert_eq!(output,"Briefing ready");
                break;
            }
            assert!(Instant::now() < deadline, "No completed run after OS wake");
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    assert!(request
        .join()
        .unwrap()
        .starts_with("POST /v1/chat/completions "));
    #[cfg(unix)]
    assert_quit();
    let engine = Engine::open(profile).unwrap();
    let count: i64 = engine
        .connection()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM occurrences WHERE schedule_id=?1",
            [&id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}
