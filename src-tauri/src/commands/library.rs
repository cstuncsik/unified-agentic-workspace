//! Desktop IPC for the isolated v1 profile. File data comes from a deliberate
//! webview selection. No command accepts a path to read from the host.
use crate::chat::{
    files::{Source, Upload},
    library::Library,
    Review, SendInput,
};
use crate::engine::Engine;
use tauri::{AppHandle, Manager, State};

#[tauri::command]
pub async fn library(
    engine: State<'_, Engine>,
    chat_id: Option<String>,
    project_id: Option<String>,
) -> Result<Library, String> {
    engine.library(chat_id.as_deref(), project_id.as_deref())
}

#[tauri::command]
pub async fn save_project(
    engine: State<'_, Engine>,
    id: Option<String>,
    name: String,
    instructions: String,
) -> Result<String, String> {
    engine.save_project(id, &name, &instructions)
}

#[tauri::command]
pub async fn remove_project(engine: State<'_, Engine>, id: String) -> Result<(), String> {
    engine.remove_project(&id)
}

#[tauri::command]
pub async fn create_chat(
    engine: State<'_, Engine>,
    project_id: Option<String>,
    temporary: bool,
    adopt_draft: bool,
) -> Result<String, String> {
    engine.create_chat(project_id.as_deref(), temporary, adopt_draft)
}

#[tauri::command]
pub async fn move_chat(
    engine: State<'_, Engine>,
    id: String,
    project_id: Option<String>,
) -> Result<(), String> {
    engine.move_chat(&id, project_id.as_deref())
}

#[tauri::command]
pub async fn save_prompt(
    engine: State<'_, Engine>,
    id: Option<String>,
    name: String,
    body: String,
) -> Result<String, String> {
    engine.save_prompt(id, &name, &body)
}

#[tauri::command]
pub async fn remove_prompt(engine: State<'_, Engine>, id: String) -> Result<(), String> {
    engine.remove_prompt(&id)
}

#[tauri::command]
pub async fn set_memory(
    engine: State<'_, Engine>,
    chat_id: Option<String>,
    project_id: Option<String>,
    enabled: bool,
) -> Result<(), String> {
    engine.set_memory(chat_id.as_deref(), project_id.as_deref(), enabled)
}

#[tauri::command]
pub async fn save_memory(
    engine: State<'_, Engine>,
    chat_id: Option<String>,
    project_id: Option<String>,
    id: Option<String>,
    body: String,
    run_id: Option<String>,
) -> Result<String, String> {
    engine.save_memory(
        chat_id.as_deref(),
        project_id.as_deref(),
        id,
        &body,
        run_id.as_deref(),
    )
}

#[tauri::command]
pub async fn remove_memory(
    engine: State<'_, Engine>,
    chat_id: Option<String>,
    project_id: Option<String>,
    id: String,
) -> Result<(), String> {
    engine.remove_memory(chat_id.as_deref(), project_id.as_deref(), &id)
}

#[tauri::command]
pub async fn import_file(app: AppHandle, input: Upload) -> Result<Source, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Engine>().import_file(input))
        .await
        .map_err(|_| "File processing was interrupted. Try again.")?
}

#[tauri::command]
pub async fn remove_file(engine: State<'_, Engine>, id: String) -> Result<(), String> {
    engine.remove_file(&id)
}

#[tauri::command]
pub async fn inspect_chat(engine: State<'_, Engine>, input: SendInput) -> Result<Review, String> {
    engine.inspect_chat(&input)
}
