use tauri::State;

use crate::accounts::{Account, AccountInput};
use crate::engine::Engine;

#[tauri::command]
pub async fn list_accounts(engine: State<'_, Engine>) -> Result<Vec<Account>, String> {
    engine.list_accounts()
}

#[tauri::command]
pub async fn save_account(
    engine: State<'_, Engine>,
    input: AccountInput,
) -> Result<Account, String> {
    engine.save_account(input)
}

#[tauri::command]
pub async fn remove_account(
    engine: State<'_, Engine>,
    id: String,
    revision: i64,
) -> Result<(), String> {
    engine.remove_account(&id, revision)
}

#[tauri::command]
pub async fn refresh_models(
    engine: State<'_, Engine>,
    id: String,
    revision: i64,
) -> Result<Account, String> {
    engine.refresh_models(&id, revision).await
}
