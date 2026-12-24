use std::{
    process::Command,
    thread,
    time::{Duration, Instant},
};

#[test]
fn run_due_exits_without_shell_discovery_gui_or_storage() {
    let dir = tempfile::tempdir().unwrap();
    let shell = dir.path().join("sh");
    #[cfg(unix)]
    {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        fs::write(&shell, "#!/bin/sh\necho invoked > \"$HOME/shell-ran\"\n").unwrap();
        fs::set_permissions(&shell, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_uaw"))
        .env_clear()
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .env("PATH", dir.path())
        .env("SHELL", shell)
        .env("UAW_TEST_DATA_DIR", dir.path().join("data"))
        .arg("--run-due")
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("headless invocation did not exit");
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(!dir.path().join("shell-ran").exists());
    assert!(!dir.path().join("data").exists());
}

// An actual standalone worker, with no shell, credential store or user profile.
#[cfg(debug_assertions)]
mod background {
    use super::*;
    use rusqlite::{params, Connection};
    use serde_json::{json, to_value};
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::{TcpListener, TcpStream},
        path::Path,
        process::Child,
    };
    use uaw_lib::engine::{Engine, Profile};

    fn worker(path: &Path) -> Child {
        assert!(path.is_absolute() && path.join("v1/chat.sqlite").is_file());
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_uaw"));
        cmd.env_clear()
            .env("HOME", path)
            .env("PATH", path)
            .env("UAW_TEST_DATA_DIR", path)
            .current_dir(path)
            .arg("--run-due");
        #[cfg(windows)]
        cmd.env("SystemRoot", std::env::var_os("SystemRoot").unwrap());
        cmd.spawn().unwrap()
    }
    fn until(mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(12);
        while !condition() {
            assert!(
                Instant::now() < deadline,
                "headless state transition timed out"
            );
            thread::sleep(Duration::from_millis(25));
        }
    }
    fn done(child: &mut Child) {
        until(|| child.try_wait().unwrap().is_some());
        assert!(child.wait().unwrap().success());
    }

    fn setup(root: &Path, listener: &TcpListener) -> (Engine, Connection) {
        let profile = Profile::isolated(root).unwrap();
        let desktop = Engine::open(profile.clone()).unwrap();
        let db = Connection::open(profile.database()).unwrap();
        db.busy_timeout(Duration::from_secs(3)).unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        db.execute(
            "INSERT INTO accounts VALUES('a','ollama','Local',?1,1,NULL,'[\"qwen3\"]','[]')",
            [endpoint],
        )
        .unwrap();
        db.execute_batch("INSERT INTO conversations(id,updated_at,draft,title) VALUES('c','now','unsaved only','Morning');
            UPDATE local_profile SET new_draft='Brief me',selected_chat='c';").unwrap();
        let plan=serde_json::from_value(json!({
            "name":"Morning","prompt":"Brief me","chatId":"c","append":true,
            "accountId":"a","revision":1,"model":"qwen3","mode":"readOnly","sources":[],"rules":[],
            "timing":{"zone":"UTC","date":"2026-01-01","time":"07:00","weekdays":[],"skipMissed":false},
            "tools":{"delegate":false,"mcp":false,"limits":{"seconds":30,"requests":1,"concurrency":1,"children":0,"depth":0}},
            "notification":{"enabled":false}
        })).unwrap();
        let review = desktop.inspect_automation(&plan).unwrap();
        desktop.create_automation(plan, review, false).unwrap();
        db.execute("UPDATE schedules SET next=unixepoch()-90", [])
            .unwrap();
        (desktop, db)
    }

    fn stream(listener: &TcpListener) -> TcpStream {
        listener.set_nonblocking(true).unwrap();
        let mut stream = None;
        until(|| {
            stream = listener.accept().ok();
            stream.is_some()
        });
        let (mut socket, _) = stream.unwrap();
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        // The request headers and JSON can arrive on separate packets.
        let mut reader = BufReader::new(&socket);
        let mut length = None;
        loop {
            let mut line = String::new();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            if line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = Some(value.trim().parse::<usize>().unwrap());
            }
        }
        let mut bytes = vec![0; length.unwrap()];
        reader.read_exact(&mut bytes).unwrap();
        let request = String::from_utf8(bytes).unwrap();
        assert!(request.contains("Brief me") && !request.contains("unsaved only"));
        write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {{\"choices\":[{{\"delta\":{{\"content\":\"Morning report\"}}}}]}}\n\n").unwrap();
        socket
    }

    fn read(db: &Connection) -> (String, String) {
        db.query_row("SELECT status,output FROM occurrences", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap()
    }

    #[test]
    fn race_two_processes_under_wal_then_reopen_while_streaming_and_cancel() {
        let root = tempfile::tempdir().unwrap();
        let profile = Profile::isolated(root.path()).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (desktop, db) = setup(root.path(), &listener);
        assert!(Engine::open(profile.clone()).is_err());
        db.execute_batch("BEGIN IMMEDIATE;").unwrap();
        let mut first = worker(root.path());
        let mut second = worker(root.path());
        thread::sleep(Duration::from_millis(250));
        db.execute_batch("COMMIT;").unwrap();
        let _pending = stream(&listener);
        until(|| {
            db.query_row(
                "SELECT count(*) FROM runs WHERE checkpoint='Morning report'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
                == 1
        });
        let run = db
            .query_row("SELECT id FROM occurrences", [], |r| r.get::<_, String>(0))
            .unwrap();
        // Neither a stale heartbeat nor the lack of a local signal proves death.
        db.execute("UPDATE occurrences SET heartbeat=0", [])
            .unwrap();
        drop(desktop);
        let desktop = Engine::open(profile.clone()).unwrap();
        let snapshot = to_value(desktop.load_chat("c").unwrap()).unwrap();
        assert_eq!(snapshot["turns"][0]["status"], "streaming");
        assert_eq!(snapshot["draft"]["text"], "unsaved only");
        assert_eq!(desktop.new_draft().unwrap().text, "Brief me");
        drop(desktop);
        let desktop = Engine::open(profile).unwrap();
        desktop.stop_chat(&run).unwrap();
        done(&mut first);
        done(&mut second);
        assert_eq!(read(&db), ("stopped".into(), "Morning report".into()));
        assert_eq!(
            db.query_row("SELECT count(*) FROM occurrences", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert!(listener.accept().is_err());
        assert!(db
            .prepare("SELECT 1 FROM conversations WHERE draft='unsaved only'")
            .unwrap()
            .exists([])
            .unwrap());
    }

    #[test]
    fn abandoned_request_is_uncertain_and_never_replayed() {
        let root = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (desktop, db) = setup(root.path(), &listener);
        drop(desktop);
        let mut child = worker(root.path());
        let _pending = stream(&listener);
        until(|| {
            db.prepare("SELECT 1 FROM runs WHERE status='streaming'")
                .unwrap()
                .exists([])
                .unwrap()
        });
        child.kill().unwrap();
        child.wait().unwrap();
        done(&mut worker(root.path()));
        assert_eq!(read(&db), ("uncertain".into(), "Morning report".into()));
        assert!(listener.accept().is_err());
        db.execute(
            "INSERT INTO schema_migrations VALUES(?1,'future','later')",
            params![99],
        )
        .unwrap();
        assert!(!worker(root.path()).wait().unwrap().success());
    }
}
