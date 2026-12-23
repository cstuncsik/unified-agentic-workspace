//! Desktop adapters. Legacy coding integrations stay outside the application boot path.
mod accounts;
mod chat;
mod commands;
mod db;
pub mod engine;
#[cfg(test)]
#[allow(dead_code)]
mod models;
mod providers;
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
            commands::accounts::list_accounts,
            commands::accounts::save_account,
            commands::accounts::remove_account,
            commands::accounts::refresh_models,
            commands::chat::list_chats,
            commands::chat::search_chats,
            commands::chat::select_chat,
            commands::chat::update_chat,
            commands::chat::branch_chat,
            commands::chat::new_draft,
            commands::chat::save_draft,
            commands::chat::load_chat,
            commands::chat::select_variant,
            commands::chat::prepare_chat,
            commands::chat::send_chat,
            commands::chat::stop_chat,
            commands::chat::reasoning_options,
            commands::config::get_app_config,
            commands::config::get_config_for_edit,
            commands::config::save_config,
        ])
        .run(tauri::generate_context!())
        .expect("error while running UAW");
}
