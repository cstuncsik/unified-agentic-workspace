//! A separate debug executable with no engine, profile, window or live endpoint.
//! Let Tauri replace inert text in a private tempdir, then restart this probe.
#[cfg(not(all(debug_assertions, unix)))]
fn main() {
    eprintln!("Run the native update fixture in a debug build on macOS or Linux.");
    std::process::exit(2);
}

#[cfg(all(debug_assertions, unix))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use minisign_verify::{PublicKey, Signature};
    use serde_json::{json, Value};
    use std::{
        fs,
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        process::Command,
        time::{Duration, Instant},
    };
    use tauri_plugin_updater::UpdaterExt;

    // The restarted process acknowledges the same one-use loopback address.
    // It never opens a path selected by an argument or environment variable.
    let port = std::env::var("UAW_FIXTURE_ACK");
    if let Ok(port) = &port {
        if std::env::args().nth(1).as_deref() != Some("--child") {
            return Err("Unexpected fixture environment".into());
        }
        if std::env::current_dir()?.join("installed").is_file() {
            TcpStream::connect(("127.0.0.1", port.parse::<u16>()?))?.write_all(b"restarted")?;
            return Ok(());
        }
    }
    if std::env::args().nth(1).as_deref() != Some("--child") {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let probe = tempfile::tempdir()?;
        let mut child = Command::new(std::env::current_exe()?)
            .arg("--child")
            .env("UAW_FIXTURE_ACK", listener.local_addr()?.port().to_string())
            .current_dir(probe.path())
            .env_remove("APPIMAGE")
            .env_remove("APPDIR")
            .spawn()?;
        let end = Instant::now() + Duration::from_secs(25);
        while Instant::now() < end {
            if let Ok((mut connection, _)) = listener.accept() {
                connection.set_read_timeout(Some(Duration::from_secs(2)))?;
                let mut ack = [0; 9];
                connection.read_exact(&mut ack)?;
                assert_eq!(&ack, b"restarted");
                assert!(child.wait()?.success());
                println!("Tauri checked the loopback manifest, installed verified inert bytes, and restarted the probe.");
                return Ok(());
            }
            if child.try_wait()?.is_some_and(|s| !s.success()) {
                return Err("Native probe failed".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
        return Err("No restart acknowledgement".into());
    }

    port?;
    let fixture: Value = serde_json::from_str(include_str!("../src/updates/fixture.json"))?;
    let decode =
        |s: &Value| String::from_utf8(STANDARD.decode(s.as_str().unwrap()).unwrap()).unwrap();
    let key = PublicKey::decode(&decode(&fixture["publicKey"]))?;
    let raw = fixture["raw"].as_str().unwrap().to_owned();
    key.verify(
        raw.as_bytes(),
        &Signature::decode(&decode(&fixture["signature"]))?,
        false,
    )?;
    let root = tempfile::tempdir()?;
    let (target, path, bytes) = if cfg!(target_os = "macos") {
        (
            "darwin-aarch64",
            root.path().join("UAW.app/Contents/MacOS/uaw"),
            STANDARD.decode(fixture["archive"].as_str().unwrap())?,
        )
    } else {
        (
            "linux-x86_64-appimage",
            root.path().join("UAW.AppImage"),
            b"harmless update fixture".to_vec(),
        )
    };
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&path, "previous")?;

    let mut context = tauri::generate_context!();
    context.config_mut().identifier = "io.n8n.uaw.update-probe".into();
    context.config_mut().app.windows.clear();
    context.package_info_mut().version = "1.0.0-rc.1".parse()?;
    context
        .config_mut()
        .plugins
        .0
        .insert("updater".into(), json!({"pubkey":fixture["publicKey"]}));
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)?;

    // Development mode permits an ephemeral HTTP loopback endpoint. Only the
    // signed metadata is served. The plugin never requests a release asset.
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}/test.json", listener.local_addr()?);
    let expected: Value = serde_json::from_str(&raw)?;
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let _ = stream.read(&mut [0; 1024]).unwrap();
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", raw.len(),raw).unwrap();
    });
    let updater = app
        .updater_builder()
        .executable_path(&path)
        .target(target)
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .endpoints(vec![url.parse()?])?
        .build()?;
    let update = tauri::async_runtime::block_on(updater.check())?.ok_or("No offer")?;
    server.join().unwrap();
    assert_eq!(update.raw_json, expected);
    assert_eq!(update.version, "1.0.0-rc.2");
    let signature = Signature::decode(&decode(&Value::String(update.signature.clone())))?;
    assert!(key.verify(b"truncated", &signature, false).is_err());
    assert_eq!(fs::read_to_string(&path)?, "previous");
    key.verify(&bytes, &signature, false)?;
    update.install(bytes)?;
    assert_eq!(fs::read_to_string(path)?, "harmless update fixture");
    root.close()?;
    fs::File::create_new("installed")?;
    app.handle().restart()
}
