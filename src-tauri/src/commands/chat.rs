use crate::accounts::Provider;
use crate::chat::{Chat, Review, SendInput, Summary, Update};
use crate::{engine::Engine, providers};
use tauri::{ipc::Channel, State};

#[tauri::command]
pub async fn list_chats(engine: State<'_, Engine>) -> Result<Vec<Summary>, String> {
    engine.list_chats()
}

#[tauri::command]
pub async fn load_chat(engine: State<'_, Engine>, id: String) -> Result<Chat, String> {
    engine.load_chat(&id)
}

#[tauri::command]
pub async fn select_variant(
    engine: State<'_, Engine>,
    id: String,
    run_id: String,
) -> Result<Chat, String> {
    engine.select_variant(&id, &run_id)
}

#[tauri::command]
pub fn reasoning_options(provider: Provider, model: String) -> Vec<&'static str> {
    providers::reasoning_options(provider, &model)
}

#[tauri::command]
pub async fn prepare_chat(
    engine: State<'_, Engine>,
    input: SendInput,
) -> Result<Option<Review>, String> {
    engine.prepare_chat(&input)
}

#[tauri::command]
pub async fn send_chat(
    engine: State<'_, Engine>,
    input: SendInput,
    review: Option<Review>,
    excluded: Vec<String>,
    on_update: Channel<Update>,
) -> Result<Chat, String> {
    engine
        .send_chat(input, review, excluded, |update| {
            // Closing a listener does not roll back or retry a paid request.
            let _ = on_update.send(update);
        })
        .await
}

#[tauri::command]
pub fn stop_chat(engine: State<'_, Engine>, run_id: String) -> Result<(), String> {
    engine.stop_chat(&run_id)
}
