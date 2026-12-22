// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // No schedules exist in 0.3. Exit before Tauri, shell discovery, or even
    // opening the profile. Do not assume that all OS arguments are UTF-8.
    if std::env::args_os().skip(1).any(|arg| arg == "--run-due") {
        return;
    }
    uaw_lib::run()
}
