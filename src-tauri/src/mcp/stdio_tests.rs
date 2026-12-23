//! A disposable local server written with POSIX shell builtins plus a
//! disposable sleep process for the cancellation test. No Node required.
use super::*;
use std::{fs, os::unix::fs::PermissionsExt, path::Path};
use tokio::time::sleep;

fn script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\nset -e\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn local(dir: &Path, action: &str) -> Server {
    let endpoint = dir.join("mcp server");
    script(
        &endpoint,
        &format!(
            "{}\n{action}",
            r#"
[ "$1" = 'a; echo literal' ] && [ "$2" = '--query' ] || exit 2
[ "$SERVICE_KEY" = 'synthetic-fixture-credential' ] || exit 3
[ -z "$HOME" ] && [ -z "$USER" ] && [ -z "$CARGO_MANIFEST_DIR" ] || exit 4
echo started >> launches
read -r probe
echo '{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"unknown"}}'
read -r init
echo '{"jsonrpc":"2.0","id":2,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"fixture","version":"1"}}}'
read -r ready
read -r list
echo '{"jsonrpc":"2.0","id":3,"result":{"tools":[{"name":"ping","inputSchema":{"type":"object"}}]}}'
read -r request || exit 0
printf '%s\n' "$request" > "$LOG"
"#
        ),
    );
    Server {
        endpoint: endpoint.display().to_string(),
        args: vec!["a; echo literal".into(), "--query".into()],
        env: BTreeMap::from([("LOG".into(), dir.join("requests").display().to_string())]),
        secret_env: Some("SERVICE_KEY".into()),
    }
}

#[tokio::test]
async fn discovery_requires_saved_trust_before_exposing_a_secret() {
    let dir = tempfile::tempdir().unwrap();
    let server = local(dir.path(), "exit 9");
    let pin = server.pin().unwrap();
    let (_stop, cancel) = watch::channel(false);
    assert_eq!(
        discover_pinned(&server, Some(KEY), cancel.clone(), None)
            .await
            .unwrap_err(),
        STALE
    );
    assert!(!dir.path().join("launches").exists());
    let found = discover_pinned(&server, Some(KEY), cancel.clone(), Some(&pin))
        .await
        .unwrap();
    assert_eq!(found.launch, pin.launch);
    script(Path::new(&server.endpoint), "echo changed > launched");
    assert_eq!(
        discover_pinned(&server, Some(KEY), cancel, Some(&found))
            .await
            .unwrap_err(),
        STALE
    );
    assert!(!dir.path().join("launched").exists());
}

#[tokio::test]
async fn stdio_is_minimal_pinned_and_cannot_launch_after_executable_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let server = local(
        dir.path(),
        r#"echo '{"jsonrpc":"2.0","id":4,"result":{"content":[{"type":"text","text":"pong synthetic-fixture-credential"}]}}'"#,
    );
    let (_stop, cancel) = watch::channel(false);
    let found = discover(&server, Some(KEY), cancel.clone()).await.unwrap();
    assert_eq!(found.protocol, "2025-06-18");
    let args = json!({"text":"$(echo literal)"});
    let response = call(
        &server,
        &found,
        Some(KEY),
        "ping",
        &args,
        cancel.clone(),
        (|| Ok(()), |_, _| Ok(())),
    )
    .await
    .unwrap();
    assert_eq!(response, "pong [redacted]");
    let request: Value =
        serde_json::from_slice(&fs::read(dir.path().join("requests")).unwrap()).unwrap();
    assert_eq!(request["method"], "tools/call");
    assert_eq!(request["params"]["arguments"], args);
    script(Path::new(&server.endpoint), r#"echo changed > launched"#);
    let error = call(
        &server,
        &found,
        Some(KEY),
        "ping",
        &args,
        cancel,
        (|| Ok(()), |_, _| panic!()),
    )
    .await
    .unwrap_err();
    assert_eq!(error, STALE);
    assert!(!dir.path().join("launched").exists());
}

#[tokio::test]
async fn stdio_cancellation_reaps_hanging_leader_and_child() {
    let dir = tempfile::tempdir().unwrap();
    let server = local(
        dir.path(),
        r#"
trap '' HUP
trap ':' TERM
/bin/sleep 15 &
child=$!
echo "$$ $child" > pids
read -r cancel
echo "$cancel" > cancelled
wait "$child" || true
wait "$child" || true
"#,
    );
    let (stop, cancel) = watch::channel(false);
    let found = discover(&server, Some(KEY), cancel.clone()).await.unwrap();
    let pids = dir.path().join("pids");
    let args = json!({});
    let stop_when_started = async {
        timeout(Duration::from_secs(5), async {
            while !pids.exists() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        stop.send(true).unwrap();
    };
    let (result, ()) = tokio::join!(
        call(
            &server,
            &found,
            Some(KEY),
            "ping",
            &args,
            cancel,
            (|| Ok(()), |_, _| Ok(()))
        ),
        stop_when_started
    );
    assert_eq!(result.unwrap_err(), CANCELLED);
    let notice: Value =
        serde_json::from_slice(&fs::read(dir.path().join("cancelled")).unwrap()).unwrap();
    assert_eq!(notice["method"], "notifications/cancelled");
    assert_eq!(notice["params"]["requestId"], 4);
    let pids = fs::read_to_string(pids).unwrap();
    assert_eq!(pids.split_whitespace().count(), 2);
    for pid in pids.split_whitespace() {
        let pid: i32 = pid.parse().unwrap();
        // SAFETY: signal zero probes the existence of our fixture process.
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
    }
}

#[tokio::test]
async fn cancel_before_start_and_during_final_policy_check_dispatch_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let server = local(dir.path(), "exit 9");
    let (stop, cancel) = watch::channel(false);
    let found = discover(&server, Some(KEY), cancel.clone()).await.unwrap();
    let revoked = call(
        &server,
        &found,
        Some(KEY),
        "ping",
        &json!({}),
        cancel.clone(),
        (|| Err("revoked".into()), |_, _| panic!()),
    )
    .await
    .unwrap_err();
    assert_eq!(revoked, "revoked");
    assert_eq!(
        fs::read_to_string(dir.path().join("launches")).unwrap(),
        "started\n"
    );
    let error = call(
        &server,
        &found,
        Some(KEY),
        "ping",
        &json!({}),
        cancel.clone(),
        (
            || Ok(()),
            |_, _| {
                stop.send(true).unwrap();
                Ok(())
            },
        ),
    )
    .await
    .unwrap_err();
    assert_eq!(error, CANCELLED);
    assert!(!dir.path().join("requests").exists());
    script(Path::new(&server.endpoint), "echo started > launched");
    assert_eq!(
        discover(&server, Some(KEY), cancel).await.unwrap_err(),
        CANCELLED
    );
    assert!(!dir.path().join("launched").exists());
}

#[tokio::test]
async fn stdio_fails_on_truncated_or_unbounded_input_and_missing_peer() {
    let dir = tempfile::tempdir().unwrap();
    let server = local(dir.path(), "exit 9");
    let (_stop, cancel) = watch::channel(false);
    script(Path::new(&server.endpoint), "read -r message; printf '{'");
    assert_eq!(
        discover(&server, Some(KEY), cancel.clone())
            .await
            .unwrap_err(),
        DISCONNECTED
    );
    script(
        Path::new(&server.endpoint),
        "read -r message; printf '%600000s' 'x'",
    );
    assert_eq!(
        discover(&server, Some(KEY), cancel.clone())
            .await
            .unwrap_err(),
        OVERSIZE
    );
    let mut missing = server;
    missing.endpoint.push_str(" (missing)");
    assert!(discover(&missing, Some(KEY), cancel).await.is_err());
}
