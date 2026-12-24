//! Desktop adapters. Legacy coding integrations stay outside the application boot path.
mod accounts;
mod agents;
mod automation;
mod chat;
pub use automation::headless;
mod checkouts;
mod commands;
mod db;
mod desktop;
pub mod engine;
mod github;
mod mcp;
#[cfg(test)]
#[allow(dead_code)]
mod models;
mod providers;
mod schema;
mod services;
mod strict_json;
mod updates;
mod util;
mod voice;

use engine::{Engine, Profile};
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            app.manage(Engine::open(Profile::resolve()?)?);
            app.manage(voice::Microphone::default());
            updates::setup(app.handle());
            desktop::install(app);
            automation::startup(app.handle().clone());
            Ok(())
        })
        .on_window_event(desktop::window_event)
        .invoke_handler(tauri::generate_handler![
            updates::update_status,
            updates::check_update,
            updates::install_update,
            desktop::desktop_preferences,
            desktop::save_desktop_preferences,
            desktop::set_quick_chat,
            desktop::quit_desktop,
            voice::prepare_dictation,
            voice::record_dictation,
            voice::end_dictation,
            automation::list_automations,
            automation::inspect_automation,
            automation::save_automation,
            automation::automation_action,
            commands::artifact_docs::list_documents,
            commands::artifact_docs::load_document,
            commands::artifact_docs::create_document,
            commands::artifact_docs::save_document_draft,
            commands::artifact_docs::save_document,
            commands::artifact_docs::restore_document,
            commands::artifact_docs::export_document,
            checkouts::workspace,
            checkouts::change_checkout,
            github::github_status,
            github::connect_github,
            github::disconnect_github,
            github::refresh_github,
            github::link_github,
            github::open_github,
            agents::inspect_agent,
            agents::probe_agent,
            agents::start_terminal,
            agents::terminal_input,
            agents::resize_terminal,
            agents::stop_terminal,
            commands::tools::coding_policy,
            commands::tools::list_integrations,
            commands::tools::save_integration,
            commands::tools::test_integration,
            commands::tools::stop_integration_test,
            commands::tools::remove_integration,
            commands::tools::set_permission,
            commands::tools::decide_tool,
            commands::tools::open_source,
            commands::accounts::list_accounts,
            commands::accounts::save_account,
            commands::accounts::remove_account,
            commands::accounts::refresh_models,
            commands::library::library,
            commands::library::save_project,
            commands::library::remove_project,
            commands::library::create_chat,
            commands::library::move_chat,
            commands::library::save_prompt,
            commands::library::remove_prompt,
            commands::library::set_memory,
            commands::library::save_memory,
            commands::library::remove_memory,
            commands::library::import_file,
            commands::library::remove_file,
            commands::library::inspect_chat,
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
        .build(tauri::generate_context!())
        .expect("error while building UAW")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested {
                code: None,
                ref api,
                ..
            } = event
            {
                if app
                    .state::<updates::Updates>()
                    .installing
                    .load(std::sync::atomic::Ordering::Acquire)
                {
                    api.prevent_exit();
                }
            }
            #[cfg(target_os = "macos")]
            if matches!(event, tauri::RunEvent::Reopen { .. }) {
                desktop::show(app);
            }
            if matches!(event, tauri::RunEvent::Exit) {
                app.state::<voice::Microphone>().cancel();
                app.state::<Engine>().active.shutdown();
                app.state::<Engine>().agents.shutdown();
            }
        });
}
