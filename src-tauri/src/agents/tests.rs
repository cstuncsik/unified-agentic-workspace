use super::*;
use std::{fs, thread};
use tokio::time::{sleep, timeout};

#[test]
fn custom_protocol_rejects_unenforceable_requests_and_secret_fields() {
    let plan = Plan {
        id: "custom".into(),
        label: "Custom".into(),
        version: "".into(),
        identity: "".into(),
        method: "".into(),
        program: "example".into(),
        args: vec![],
        fingerprint: "pin".into(),
    };
    let caps = json!({"protocol":"uaw-local-1","version":"1","identity":"fixture","requests":1,"tools":[],"hooks":false,"discovery":false});
    assert!(local_plan(&plan, &caps.to_string()).is_some());
    for (name, value) in [
        ("requests", json!(2)),
        ("tools", json!(["read"])),
        ("hooks", json!(true)),
        ("discovery", json!(true)),
        ("identity", json!("token=secret")),
    ] {
        let mut changed = caps.clone();
        changed[name] = value;
        assert!(local_plan(&plan, &changed.to_string()).is_none());
    }
    assert!(local_plan(
        &Plan {
            id: "codex".into(),
            ..plan
        },
        &caps.to_string()
    )
    .is_none());
    for value in [
        r#"{"text":"one","text":"two"}"#,
        r#"{"text":"ok","reasoning":"private"}"#,
        r#"{"text":"password=credential"}"#,
        r#"{"text":"ok","cost":-5}"#,
    ] {
        assert!(reply(value).is_none());
    }
    assert!(mcp::validate_agent_args(None, &["--api-key".into(), "example".into()]).is_err());
    assert!(mcp::validate_agent_args(None, &["--password=secret".into()]).is_err());
}

#[test]
fn terminal_approval_pins_relative_file_arguments_in_the_checkout() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(crate::engine::Profile::isolated(dir.path()).unwrap()).unwrap();
    let root = dir.path().join("checkout");
    fs::create_dir(&root).unwrap();
    let program = dir.path().join("agent.exe");
    fs::write(&program, "fixture").unwrap();
    fs::write(dir.path().join("ignored.js"), "beside executable").unwrap();
    fs::write(root.join(".gitignore"), "ignored.js\n").unwrap();
    let script = root.join("ignored.js");
    fs::write(&script, "before").unwrap();
    fs::write(
        engine.profile().config(),
        json!({"agents":{"codex":{"bin":program,"args":["ignored.js"]}}}).to_string(),
    )
    .unwrap();
    let inspect = || plan(&engine, "codex", &root).unwrap();
    let approved = inspect();
    fs::write(dir.path().join("ignored.js"), "unrelated change").unwrap();
    assert_eq!(approved, inspect());
    fs::write(&script, "edited").unwrap();
    assert_ne!(approved, inspect());
    fs::remove_file(script).unwrap();
    assert_ne!(approved, inspect());
}

#[test]
fn login_metadata_never_exposes_unrelated_credentials() {
    assert_eq!(
        login(
            "claude-code",
            r#"{"loggedIn":true,"email":"fixture@example.test","key":"private"}"#
        )
        .as_deref(),
        Some("fixture@example.test")
    );
    assert_eq!(
        login(
            "claude-code",
            r#"{"loggedIn":false,"email":"fixture@example.test"}"#
        )
        .as_deref(),
        Some("Signed out")
    );
    assert_eq!(
        login("codex", "Logged in using API key sk-fake-value-1234").as_deref(),
        Some("Codex CLI login")
    );
    assert_eq!(login("gemini", "unknown"), None);
    assert_eq!(login("codex", "unknown"), None);
}

#[cfg(unix)]
#[tokio::test]
async fn native_command_preserves_literals_and_never_inherits_provider_environment() {
    let dir = tempfile::tempdir().unwrap();
    let (_tx, rx) = watch::channel(false);
    let result=command("/bin/sh",&[
        "-c".into(),r#"[ -z "$USER$HOME$CARGO_MANIFEST_DIR$ANTHROPIC_API_KEY$OPENAI_API_KEY" ] || exit 2; printf '%s' "$1""#.into(),
        "fixture".into(),"$(touch unexpected); echo $HOME".into()
    ],dir.path().to_str().unwrap(),rx,|_|{}).await;
    assert!(result.success);
    assert_eq!(result.text, "$(touch unexpected); echo $HOME");
    assert!(!dir.path().join("unexpected").exists());
    let (_tx, rx) = watch::channel(true);
    let stopped = command(
        "/bin/sh",
        &["-c".into(), "touch denied".into()],
        dir.path().to_str().unwrap(),
        rx,
        |_| panic!(),
    )
    .await;
    assert!(!stopped.success);
    assert!(!dir.path().join("denied").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn custom_agent_requires_live_trust_and_cannot_read_the_workspace() {
    use crate::engine::Profile;
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap();
    let program = dir.path().join("agent");
    fs::write(
        &program,
        include_str!("../../../scripts/feasibility/agent-fixture.sh"),
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(
        engine.profile().config(),
        json!({"agents":{"custom":{"bin":program}}}).to_string(),
    )
    .unwrap();
    let c = Checkout {
        id: "id".into(),
        path: dir.path().to_string_lossy().into_owned(),
        branch: None,
        common: "".into(),
        git_dir: "".into(),
        identity: "".into(),
        kind: "primary".into(),
        repository: "".into(),
    };
    let inspection = Inspection {
        checkout: c.id.clone(),
        path: c.path.clone(),
        plan: plan(&engine, "custom", dir.path()).unwrap(),
        policy: 1,
        snapshot: "stamp".into(),
        settings: vec![],
    };
    assert!(prepare(&engine, "custom", &c).is_err());
    let report = capabilities(inspection.clone(), || async { Ok(()) })
        .await
        .unwrap();
    if !report.restricted {
        // A nested seatbelt sandbox or a kernel without Landlock must fail
        // closed. The desktop suite additionally requires actual confinement.
        assert!(prepare(&engine, "custom", &c).is_err());
        return;
    }
    engine
        .agents
        .remember("chat", &inspection, &report)
        .unwrap();
    let plan = prepare(&engine, "custom", &c).unwrap();
    assert!(!report.resume && report.headless && report.structured);
    let (_tx, rx) = watch::channel(false);
    let result = delegate(
        &engine,
        &plan,
        &c,
        "Selected context",
        rx.clone(),
        |_| {},
        || Ok(()),
    )
    .await;
    assert!(result.success);
    assert_eq!(result.input, Some(21));
    assert_eq!(result.text, "The fixture verified the selected change.");
    // A separate worker has no live desktop trust registry. It must use
    // just the already approved one-shot identity and recheck its binary.
    let worker = Engine::worker(engine.profile().clone()).unwrap();
    let result = delegate(
        &worker,
        &plan,
        &c,
        "Selected context",
        rx.clone(),
        |_| {},
        || Ok(()),
    )
    .await;
    assert!(result.success);
    assert_eq!(result.input, Some(21));
    fs::write(dir.path().join("private"), "hidden").unwrap();
    fs::write(
        &program,
        format!(
            "#!/bin/sh\nread -r secret < '{}/private' && exit 10\necho changed > '{}/private'\n",
            c.path, c.path
        ),
    )
    .unwrap();
    assert!(prepare(&engine, "custom", &c).is_err());
    assert!(recheck(&worker, &plan, &c).is_err());
    let cmd = local_command(program.to_str().unwrap(), "--uaw-once").unwrap();
    let rejected = process::run(cmd, b"", rx, |_| {}, 4096, Duration::from_secs(5)).await;
    assert!(!rejected.success);
    assert_eq!(
        fs::read_to_string(dir.path().join("private")).unwrap(),
        "hidden"
    );
}

const ACTOR: &str = "agents::tests::process_fixture";
#[test]
fn process_fixture() {
    // Only subprocesses spawned below receive this role and disposable cwd.
    match std::env::var("UAW_PROCESS_FIXTURE").as_deref() {
        Ok("leader") => {
            #[cfg(unix)]
            // SAFETY: set a signal disposition only inside this fixture process.
            unsafe {
                libc::signal(libc::SIGTERM, libc::SIG_IGN);
            }
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([ACTOR, "--exact"])
                .env("UAW_PROCESS_FIXTURE", "child")
                .spawn()
                .unwrap();
            fs::write("leader", std::process::id().to_string()).unwrap();
            child.wait().unwrap();
        }
        Ok("child") => {
            #[cfg(unix)]
            // SAFETY: the fixture intentionally leaves the parent's group.
            unsafe {
                libc::signal(libc::SIGTERM, libc::SIG_DFL);
                assert!(libc::setsid() > 1);
            }
            fs::write("child", std::process::id().to_string()).unwrap();
        }
        _ => return,
    }
    thread::sleep(Duration::from_secs(15));
}

#[cfg(unix)]
fn live(pid: u32) -> bool {
    // SAFETY: signal zero is only an existence check.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}
#[cfg(windows)]
fn live(pid: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_TIMEOUT},
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    // SAFETY: borrow our fixture handle for a nonblocking wait then close it.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return false;
        }
        let active = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
        CloseHandle(process);
        active
    }
}

#[tokio::test]
async fn cancellation_reaps_the_process_tree() {
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args([ACTOR, "--exact"])
        .current_dir(dir.path())
        .env_clear()
        .env("UAW_PROCESS_FIXTURE", "leader");
    let (stop, rx) = watch::channel(false);
    let fixture = process::run(cmd, b"", rx, |_| {}, 4096, Duration::from_secs(12));
    let cancel = async {
        let pids = timeout(Duration::from_secs(8), async {
            loop {
                let pids: Vec<u32> = ["leader", "child"]
                    .iter()
                    .filter_map(|name| fs::read_to_string(dir.path().join(name)).ok()?.parse().ok())
                    .collect();
                if pids.len() == 2 {
                    break pids;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        assert!(pids.iter().all(|p| live(*p)));
        stop.send(true).unwrap();
        pids
    };
    let (result, pids) = tokio::join!(fixture, cancel);
    assert!(!result.success && !result.uncertain, "{}", result.text);
    assert!(pids.iter().all(|p| !live(*p)));
}
