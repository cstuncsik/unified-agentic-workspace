//! Only Settings crosses the IPC boundary in 0.2. Legacy integrations remain
//! available to their regression suites without joining the application boot path.

mod commands;
mod db;
pub mod engine;
#[cfg(test)]
#[allow(dead_code)]
mod models;
mod services;
mod util;

use engine::{Engine, Profile};
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            app.manage(Engine::open(Profile::resolve()?)?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::config::get_app_config,
            commands::config::get_config_for_edit,
            commands::config::save_config,
        ])
        .run(tauri::generate_context!())
        .expect("error while running UAW");
}
