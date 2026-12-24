use crate::chat::tools::{
    config::{Edit, Integration, Permission},
    search,
};
use crate::engine::Engine;
use tauri::{AppHandle, Manager, State};

#[tauri::command]
pub async fn list_integrations(
    engine: State<'_, Engine>,
    project_id: Option<String>,
) -> Result<Vec<Integration>, String> {
    engine.list_integrations(project_id.as_deref())
}
#[tauri::command]
pub async fn save_integration(app: AppHandle, input: Edit) -> Result<Integration, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<Engine>().save_integration(input))
        .await
        .map_err(|_| "Could not verify the integration. Check the server and try again.")?
}
#[tauri::command]
pub async fn test_integration(
    engine: State<'_, Engine>,
    id: String,
    revision: i64,
) -> Result<Integration, String> {
    engine.test_integration(&id, revision).await
}
#[tauri::command]
pub async fn remove_integration(
    engine: State<'_, Engine>,
    id: String,
    revision: i64,
) -> Result<(), String> {
    engine.remove_integration(&id, revision)
}
#[tauri::command]
pub async fn set_permission(engine: State<'_, Engine>, input: Permission) -> Result<(), String> {
    engine.set_permission(input)
}
#[tauri::command]
pub async fn decide_tool(
    engine: State<'_, Engine>,
    id: String,
    approve: bool,
) -> Result<(), String> {
    if engine.decide_tool(&id, approve)? {
        crate::automation::wake()?
    }
    Ok(())
}
#[tauri::command]
pub async fn open_source(url: String) -> Result<(), String> {
    open::that_detached(search::source(&url)?)
        .map_err(|_| "Could not open this source in the browser.".into())
}

#[tauri::command]
pub fn stop_integration_test(engine: State<'_, Engine>, id: String) -> Result<(), String> {
    engine.stop_integration_test(&id)
}

#[tauri::command]
pub fn coding_policy(
    engine: State<'_, Engine>,
    project: String,
    mode: Option<String>,
) -> Result<String, String> {
    let db = engine.connection()?;
    let error = "Could not load the project's coding permissions.";
    if let Some(mode) = mode {
        db.execute(
            "UPDATE projects SET coding=?2 WHERE id=?1",
            rusqlite::params![project, mode],
        )
        .map_err(|_| error)?;
    }
    db.query_row("SELECT coding FROM projects WHERE id=?1", [project], |r| {
        r.get(0)
    })
    .map_err(|_| error.into())
}
