//! IPC transports document identifiers, never a caller-chosen filesystem path.
use crate::{
    chat::{
        artifacts::{share, Document, Format, Summary, MAX_SOURCE},
        tools::export_text,
    },
    engine::{Engine, Profile},
};
use std::path::Path;
use tauri::State;

#[tauri::command]
pub async fn list_documents(
    engine: State<'_, Engine>,
    chat_id: String,
) -> Result<Vec<Summary>, String> {
    engine.list_documents(&chat_id)
}

#[tauri::command]
pub async fn load_document(
    engine: State<'_, Engine>,
    chat_id: String,
    id: String,
) -> Result<Document, String> {
    engine.load_document(&chat_id, &id)
}

#[tauri::command]
pub async fn create_document(
    engine: State<'_, Engine>,
    chat_id: String,
    title: String,
    format: Format,
    run_id: Option<String>,
) -> Result<Document, String> {
    engine.create_document(&chat_id, &title, format, run_id.as_deref())
}

#[tauri::command]
pub async fn save_document_draft(
    engine: State<'_, Engine>,
    chat_id: String,
    id: String,
    base: String,
    source: Option<String>,
    draft_version: i64,
) -> Result<i64, String> {
    engine.save_document_draft(&chat_id, &id, &base, source.as_deref(), draft_version)
}

#[tauri::command]
pub async fn save_document(
    engine: State<'_, Engine>,
    chat_id: String,
    id: String,
    base: String,
    source: String,
    draft_version: i64,
) -> Result<Document, String> {
    engine.save_document(&chat_id, &id, &base, &source, draft_version)
}

#[tauri::command]
pub async fn restore_document(
    engine: State<'_, Engine>,
    chat_id: String,
    id: String,
    revision_id: String,
    selected: String,
    draft_version: i64,
) -> Result<Document, String> {
    engine.restore_document(&chat_id, &id, &revision_id, &selected, draft_version)
}

const EXPORT: &str = "Could not verify the export. Choose a new file with a simple name outside UAW’s profile. Existing files must be unlinked, non-executable UTF-8 text up to 256 KiB.";

#[tauri::command]
pub async fn export_document(
    engine: State<'_, Engine>,
    chat_id: String,
    id: String,
    revision_id: String,
) -> Result<bool, String> {
    let saved = share(&*engine.connection()?, &chat_id, &id, &revision_id)?;
    let profile = engine.profile().clone();
    // Resolve the revision before opening any UI and release the DB lock.
    tauri::async_runtime::spawn_blocking(move || {
        choose_export(&profile, &saved.format, &saved.source)
    })
    .await
    .map_err(|_| "Export was interrupted. Check the destination before retrying.")?
}

fn choose_export(profile: &Profile, format: &str, source: &str) -> Result<bool, String> {
    // Keep all model-controlled data out of paths and native dialog text.
    let extension = match format {
        "markdown" => "md",
        "html" => "html",
        "react" => "jsx",
        "svg" => "svg",
        "mermaid" => "mmd",
        _ => "txt",
    };
    let name = format!("artifact.{extension}");
    let profile_dir = profile
        .database()
        .parent()
        .ok_or(EXPORT)?
        .canonicalize()
        .map_err(|_| EXPORT)?;
    #[cfg(debug_assertions)]
    if profile.is_isolated() && std::env::var("UAW_E2E_EXPORT").as_deref() == Ok("1") {
        let dir = profile_dir.join("exports");
        if let Err(error) = std::fs::create_dir(&dir) {
            if error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(EXPORT.to_string());
            }
        }
        if dir.canonicalize().as_deref().ok() != Some(&dir) {
            return Err(EXPORT.to_string());
        }
        return export_text(&dir.join(name), source, MAX_SOURCE, || false)
            .map_err(|_| EXPORT.to_string());
    }
    let Some(path) = rfd::FileDialog::new()
        .set_title("Export saved artifact source")
        .set_file_name(name)
        .save_file()
    else {
        return Ok(false);
    };
    export(&path, &profile_dir, source, confirm_replace)
}

fn confirm_replace() -> bool {
    rfd::MessageDialog::new()
        .set_title("Replace this file?")
        .set_description(
            "Replace the selected file with this saved version? This cannot be undone.",
        )
        .set_level(rfd::MessageLevel::Warning)
        .set_buttons(rfd::MessageButtons::YesNo)
        .show()
        == rfd::MessageDialogResult::Yes
}

fn export(
    path: &Path,
    profile: &Path,
    source: &str,
    confirm: impl Fn() -> bool,
) -> Result<bool, String> {
    let root = path
        .parent()
        .ok_or(EXPORT)?
        .canonicalize()
        .map_err(|_| EXPORT)?;
    if root.starts_with(profile) {
        return Err(EXPORT.into());
    }
    let target = root.join(path.file_name().ok_or(EXPORT)?);
    export_text(&target, source, MAX_SOURCE, confirm).map_err(|_| EXPORT.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn profile_paths_never_reach_overwrite_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().canonicalize().unwrap();
        let database = profile.join("chat.sqlite");
        fs::write(&database, "original").unwrap();
        assert!(export(&database, &profile, "source", || panic!()).is_err());
        assert_eq!(fs::read_to_string(database).unwrap(), "original");
    }
}
