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
