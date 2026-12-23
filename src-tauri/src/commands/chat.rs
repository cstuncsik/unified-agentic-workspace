use crate::accounts::Provider;
use crate::chat::{Chat, ChatChange, Draft, Review, SearchHit, SendInput, Summary, Update};
use crate::{engine::Engine, providers};
use tauri::{ipc::Channel, State};

#[tauri::command]
pub async fn list_chats(engine: State<'_, Engine>) -> Result<Vec<Summary>, String> {
    engine.list_chats()
}

#[tauri::command]
pub async fn search_chats(
    engine: State<'_, Engine>,
    query: String,
) -> Result<Vec<SearchHit>, String> {
    engine.search_chats(&query)
}

#[tauri::command]
pub async fn select_chat(engine: State<'_, Engine>, id: Option<String>) -> Result<(), String> {
    engine.select_chat(id.as_deref())
}

#[tauri::command]
pub async fn update_chat(
    engine: State<'_, Engine>,
    id: String,
    change: ChatChange,
) -> Result<(), String> {
    engine.update_chat(&id, change)
}

#[tauri::command]
pub async fn branch_chat(
    engine: State<'_, Engine>,
    id: String,
    point: Option<String>,
) -> Result<String, String> {
    engine.branch_chat(&id, point.as_deref())
}

#[tauri::command]
pub async fn new_draft(engine: State<'_, Engine>) -> Result<Draft, String> {
    engine.new_draft()
}

#[tauri::command]
pub async fn save_draft(
    engine: State<'_, Engine>,
    id: Option<String>,
    draft: Draft,
) -> Result<(), String> {
    engine.save_draft(id.as_deref(), &draft)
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
