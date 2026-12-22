//! IPC adapter. Only the engine chooses where profile settings are stored.

use std::collections::BTreeMap;

use serde::Serialize;
use tauri::State;

use crate::engine::Engine;
use crate::services::config;

#[derive(Serialize)]
// Intentional camelCase: matches xterm's `Terminal({ fontSize, theme })` option names — the
// only camelCase serde boundary in src-tauri. Don't "fix" this to snake_case.
#[serde(rename_all = "camelCase")]
pub struct TerminalOut {
    font_size: u16,
    theme: BTreeMap<String, String>,
}

#[derive(Serialize)]
pub struct AppConfigOut {
    terminal: TerminalOut,
    warning: Option<String>,
}

/// Terminal theme/font-size + a parse warning for the frontend.
#[tauri::command]
pub fn get_app_config(engine: State<'_, Engine>) -> AppConfigOut {
    let (cfg, warning) = engine.read_config();
    AppConfigOut {
        terminal: TerminalOut {
            font_size: cfg.terminal.font_size,
            theme: cfg.terminal.theme,
        },
        warning,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigForEdit {
    agents: BTreeMap<String, config::AgentEdit>,
    font_size: u16,
    warning: Option<String>,
}

/// Editable config for the Settings form (per-agent bin/args + fontSize) + a
/// parse warning so the form can flag an unparseable file up front.
#[tauri::command]
pub fn get_config_for_edit(engine: State<'_, Engine>) -> ConfigForEdit {
    let (cfg, warning) = engine.read_config();
    let (agents, font_size) = config::edit_view(&cfg);
    ConfigForEdit {
        agents,
        font_size,
        warning,
    }
}

/// Merge the edited fields into config.json (preserving theme/unknown keys) and
/// return the merged terminal config for live-apply. Err (validation or fs)
/// rejects the invoke; the frontend catches it.
#[tauri::command]
pub fn save_config(
    engine: State<'_, Engine>,
    edits: config::EditConfig,
) -> Result<TerminalOut, String> {
    let terminal = engine.save_config(&edits)?;
    Ok(TerminalOut {
        font_size: terminal.font_size,
        theme: terminal.theme,
    })
}
