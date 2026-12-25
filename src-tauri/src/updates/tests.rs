use super::*;
use crate::engine::Profile;
use std::io::{Read, Write};

// Generated once using the Tauri CLI and a discarded disposable private key.
// Only the public key, signed JSON and signatures over inert bytes are stored.
fn fixture() -> (Feed, Value) {
    let data: Value = serde_json::from_str(include_str!("fixture.json")).unwrap();
    let feed = Feed {
        name: "preview",
        target: "linux-x86_64-deb",
        key: release_key(data["publicKey"].as_str().unwrap()).unwrap(),
    };
    (feed, data)
}

#[test]
fn signed_preview_is_bound_to_version_channel_platform_and_bytes() {
    let (mut feed, data) = fixture();
    let raw = data["raw"].as_str().unwrap().as_bytes();
    let sig = data["signature"].as_str().unwrap();
    let version = Version::parse("1.0.0-rc.1").unwrap();
    let manifest = validate(&feed, &version, raw, sig).unwrap().unwrap();
    let artifact = manifest["platforms"][feed.target]["signature"]
        .as_str()
        .unwrap();
    verify(&feed.key, b"harmless update fixture", artifact).unwrap();
    assert!(verify(&feed.key, b"damaged", artifact).is_err());
    assert!(verify(&feed.key, b"harmless update fixture", sig).is_err());
    assert!(validate(&feed, &version, raw, "invalid").is_err());
    assert!(validate(&feed, &version, &raw[1..], sig).is_err());
    for v in ["1.0.0-rc.2", "1.0.0-rc.3"] {
        assert!(validate(&feed, &Version::parse(v).unwrap(), raw, sig)
            .unwrap()
            .is_none());
    }
    feed.target = "windows-x86_64";
    assert!(validate(&feed, &version, raw, sig).is_err());
    feed.target = "linux-x86_64-deb";
    let preview = feed.endpoint();
    feed.name = "stable";
    assert_ne!(feed.endpoint(), preview);
    assert!(!preview.contains("latest"));
    assert!(validate(&feed, &Version::new(1, 0, 0), raw, sig).is_err());
}

#[test]
fn legacy_key_and_non_release_builds_cannot_opt_in() {
    assert!(release_key(&STANDARD.encode(format!("different comment\n{LEGACY_KEY}\n"))).is_none());
    assert!(release_key("garbage").is_none());
    assert_eq!(channel(&Version::new(1, 2, 3)), Some("stable"));
    for v in [
        "0.1.8",
        "2.0.0",
        "1.0.0-rc",
        "1.0.0-dev.1",
        "1.0.0-rc.1.2",
        "1.0.0+local",
    ] {
        assert_eq!(channel(&Version::parse(v).unwrap()), None);
    }
}

#[tokio::test]
async fn incomplete_unavailable_and_excessive_downloads_fail_before_install() {
    let (feed, fixture) = fixture();
    let payload = b"harmless update fixture";
    let manifest: Value = serde_json::from_str(fixture["raw"].as_str().unwrap()).unwrap();
    let signature = manifest["platforms"][feed.target]["signature"]
        .as_str()
        .unwrap();
    for (status, length, limit, valid) in [
        (404, 23, 64, false),
        (200, 30, 64, false),
        (200, 23, 9, false),
        (200, 23, 64, true),
    ] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut connection, _) = listener.accept().unwrap();
            let _ = connection.read(&mut [0; 1024]);
            let _ = write!(
                connection,
                "HTTP/1.1 {status} Test\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
            );
            let _ = connection.write_all(payload);
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let received = std::cell::Cell::new(0);
        let result = fetch(&client, &url, limit, |p| received.set(p.received)).await;
        server.join().unwrap();
        assert_eq!(result.is_ok(), valid);
        if valid {
            verify(&feed.key, &result.unwrap(), signature).unwrap();
            assert_eq!(received.get(), payload.len());
        }
    }
}

#[test]
fn update_waits_for_workers_and_leaves_approvals_untouched() {
    let root = tempfile::tempdir().unwrap();
    let engine = Engine::open(Profile::isolated(root.path()).unwrap()).unwrap();
    let mic = Microphone::default();
    let profile = engine.profile();
    let worker = profile.worker_gate(false).unwrap();
    assert!(profile.worker_gate(false).is_ok());
    assert!(profile.worker_gate(true).is_err());
    drop(worker);
    let gate = profile.worker_gate(true).unwrap();
    assert!(profile.worker_gate(false).is_err());
    idle(&engine, &mic).unwrap();
    engine.connection().unwrap().execute_batch("
        INSERT INTO schedules(id,version,plan,grant_hash,consent,state) VALUES('s',1,'{}','test',1,'paused');
        INSERT INTO occurrences(id,schedule_id,version,mode,kind,due,missed,status)
        VALUES('run','s',1,'ask','scheduled',0,0,'approval');
        INSERT INTO schedule_approvals(id,occurrence,proposal) VALUES('q','run','review');").unwrap();
    assert!(idle(&engine, &mic).is_err());
    drop(gate);
    drop(engine);
    let reopened = Engine::open(Profile::isolated(root.path()).unwrap()).unwrap();
    assert!(idle(&reopened, &mic).is_err());
    let waiting: bool = reopened
        .connection()
        .unwrap()
        .query_row(
            "SELECT decision IS NULL FROM schedule_approvals WHERE id='q'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(waiting);
}
