// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    for arg in std::env::args_os().skip(1) {
        if arg == "--run-due" || arg == "--remove-scheduler" {
            if uaw_lib::headless(arg == "--remove-scheduler").is_err() {
                eprintln!("UAW background task unavailable. Check Automations.");
                std::process::exit(1);
            }
            return;
        }
    }
    uaw_lib::run()
}
