//! Desktop-only integration. Quick chat is the main webview in a compact
//! native window, so there is still only one owner of each draft and stream.
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::engine::Engine;
use crate::voice::{Destination, Microphone};

const DATABASE: &str = "Couldn’t read or save desktop preferences. Reopen the app and try again.";
const CONFLICT: &str = "This shortcut is taken or unavailable. Try a different combination.";
const UNAVAILABLE: &str =
    "Global shortcuts are unavailable in this session. Open Quick chat from the conversation header.";
const WINDOW: &str = "Couldn’t resize this window. Exit full screen or resize it manually.";

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    pub voice: Option<Destination>,
    shortcut: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    preferences: Preferences,
    active: bool,
    available: bool,
}

pub fn preferences(engine: &Engine) -> Result<Preferences, String> {
    let data: Option<String> = engine
        .connection()?
        .query_row(
            "SELECT desktop_preferences FROM local_profile WHERE id=1",
            [],
            |r| r.get(0),
        )
        .map_err(|_| DATABASE)?;
    match data {
        Some(s) => serde_json::from_str(&s).map_err(|_| DATABASE.into()),
        None => Ok(Preferences::default()),
    }
}

fn store(engine: &Engine, prefs: &Preferences) -> Result<(), String> {
    let json = serde_json::to_string(prefs).map_err(|_| DATABASE)?;
    engine
        .connection()?
        .execute(
            "UPDATE local_profile SET desktop_preferences=?1 WHERE id=1",
            [json],
        )
        .map_err(|_| DATABASE)?;
    Ok(())
}

struct Geometry {
    size: PhysicalSize<u32>,
    position: Option<PhysicalPosition<i32>>,
    maximized: bool,
}

#[derive(Default)]
pub struct Desktop {
    previous: Mutex<Option<Geometry>>,
    available: bool,
    active: AtomicU32,
    editing: Mutex<()>,
}

impl Desktop {
    fn status(&self, preferences: Preferences) -> Status {
        Status {
            preferences,
            active: self.active.load(Ordering::Acquire) != 0,
            available: self.available,
        }
    }
}

// Reserve only the chords offered by the editor. In particular, reject
// unmodified keys and the application's regular navigation shortcuts.
fn parse(value: &str) -> Result<Shortcut, String> {
    let invalid = "Choose two modifiers and a letter or Space.";
    let (prefix, key) = value.rsplit_once('+').ok_or(invalid)?;
    if !matches!(
        prefix,
        "CommandOrControl+Shift" | "CommandOrControl+Alt" | "Alt+Shift"
    ) || !(key == "Space" || (key.len() == 1 && key.as_bytes()[0].is_ascii_uppercase()))
    {
        return Err(invalid.into());
    }
    value.parse().map_err(|_| invalid.into())
}

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn install(app: &tauri::App) {
    let handle = app.handle();
    let supported = !cfg!(target_os = "linux")
        || (std::env::var_os("DISPLAY").is_some()
            && std::env::var_os("WAYLAND_DISPLAY").is_none()
            && std::env::var("XDG_SESSION_TYPE").as_deref() != Ok("wayland"));
    let plugin = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, key, event| {
            if event.state == ShortcutState::Pressed
                && app.state::<Desktop>().active.load(Ordering::Acquire) == key.id()
            {
                show(app);
                let _ = app.emit_to("main", "uaw-quick-chat", ());
            }
        })
        .build();
    // A registration failure (including a conflict after restart) must not
    // prevent ordinary chat or change Close behavior.
    let available = supported && handle.plugin(plugin).is_ok();
    app.manage(Desktop {
        available,
        ..Desktop::default()
    });
    if available {
        if let Some(key) = preferences(&app.state::<Engine>())
            .ok()
            .and_then(|p| p.shortcut)
            .and_then(|s| parse(&s).ok())
        {
            if handle.global_shortcut().register(key).is_ok() {
                app.state::<Desktop>()
                    .active
                    .store(key.id(), Ordering::Release);
            }
        }
    }
}

pub fn window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        if window.label() != "main" {
            return;
        }
        if window
            .state::<crate::updates::Updates>()
            .installing
            .load(Ordering::Acquire)
        {
            api.prevent_close();
            return;
        }
        window.state::<Microphone>().cancel();
        if window.state::<Desktop>().active.load(Ordering::Acquire) != 0 {
            // Keep a taskbar/Dock affordance even if the keyboard becomes
            // unavailable. Full Quit uses AppHandle::exit and bypasses Close.
            if window.minimize().is_ok() {
                api.prevent_close();
            }
        }
    }
}

#[tauri::command]
pub async fn desktop_preferences(
    state: State<'_, Desktop>,
    engine: State<'_, Engine>,
) -> Result<Status, String> {
    Ok(state.status(preferences(&engine)?))
}

// Claim the replacement first. A conflict never releases a working shortcut.
// Gate callbacks by the active id, including while replacing a binding.
fn rebind(
    active: &AtomicU32,
    previous: Option<Shortcut>,
    next: Option<Shortcut>,
    register: impl Fn(Shortcut) -> Result<(), String>,
    unregister: impl Fn(Shortcut) -> Result<(), String>,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if next == previous {
        return save();
    }
    if let Some(key) = next {
        register(key)?;
    }
    if let Some(old) = previous {
        if let Err(error) = unregister(old) {
            if let Some(key) = next {
                unregister(key)?;
            }
            return Err(error);
        }
    }
    active.store(0, Ordering::Release);
    if let Err(error) = save() {
        if let Some(key) = next {
            unregister(key)?;
        }
        if let Some(old) = previous {
            register(old)?;
            active.store(old.id(), Ordering::Release);
        }
        return Err(error);
    }
    active.store(next.map_or(0, |k| k.id()), Ordering::Release);
    Ok(())
}

#[tauri::command]
pub async fn save_desktop_preferences(
    app: AppHandle,
    state: State<'_, Desktop>,
    engine: State<'_, Engine>,
    input: Preferences,
) -> Result<Status, String> {
    let _guard = state.editing.lock().map_err(|_| DATABASE)?;
    let old = preferences(&engine)?;
    if let Some(voice) = &input.voice {
        if input.voice != old.voice {
            voice.account(&engine)?;
        }
    }
    let old_key = old
        .shortcut
        .as_deref()
        .and_then(|s| parse(s).ok())
        .filter(|k| k.id() == state.active.load(Ordering::Acquire));
    let new_key = input.shortcut.as_deref().map(parse).transpose()?;
    if !state.available && new_key.is_some() && input.shortcut != old.shortcut {
        return Err(UNAVAILABLE.into());
    }
    // Allow changing voice independently while a saved shortcut is unavailable.
    if !state.available
        || (old_key.is_none() && input.shortcut == old.shortcut && input.voice != old.voice)
    {
        store(&engine, &input)?;
    } else {
        rebind(
            &state.active,
            old_key,
            new_key,
            |key| {
                app.global_shortcut()
                    .register(key)
                    .map_err(|_| CONFLICT.into())
            },
            |key| {
                app.global_shortcut()
                    .unregister(key)
                    .map_err(|_| "Couldn’t release this shortcut. Quit and reopen UAW.".into())
            },
            || store(&engine, &input),
        )?;
    }
    Ok(state.status(input))
}

#[tauri::command]
pub async fn set_quick_chat(
    window: tauri::WebviewWindow,
    state: State<'_, Desktop>,
    quick: bool,
) -> Result<(), String> {
    let mut previous = state.previous.lock().map_err(|_| WINDOW)?;
    if quick && previous.is_none() {
        if window.is_fullscreen().map_err(|_| WINDOW)? {
            return Err(WINDOW.into());
        }
        let size = window.inner_size().map_err(|_| WINDOW)?;
        let position = window.outer_position().ok();
        let maximized = window.is_maximized().map_err(|_| WINDOW)?;
        if maximized {
            window.unmaximize().map_err(|_| WINDOW)?;
        }
        let size_hint = size.to_logical::<f64>(window.scale_factor().unwrap_or(1.0));
        window
            .set_size(LogicalSize::new(
                560.0_f64.min(size_hint.width),
                620.0_f64.min(size_hint.height),
            ))
            .map_err(|_| WINDOW)?;
        let _ = window.center();
        *previous = Some(Geometry {
            size,
            position,
            maximized,
        });
    } else if !quick {
        if let Some(old) = previous.take() {
            let _ = window.unmaximize();
            let _ = window.set_size(old.size);
            if let Some(position) = old.position {
                let _ = window.set_position(position);
            }
            if old.maximized {
                let _ = window.maximize();
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub fn quit_desktop(app: AppHandle) {
    app.exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Profile;

    #[test]
    fn shortcuts_must_be_deliberate_and_bindings_survive_restart() {
        for invalid in [
            "A",
            "CommandOrControl+K",
            "Ctrl+Q",
            "Shift+X",
            "CommandOrControl+Shift+Enter",
        ] {
            assert!(parse(invalid).is_err());
        }
        let dir = tempfile::tempdir().unwrap();
        let open = || Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap();
        let value = "CommandOrControl+Shift+Space";
        assert!(parse(value).is_ok());
        let engine = open();
        assert!(preferences(&engine).unwrap().shortcut.is_none());
        store(
            &engine,
            &Preferences {
                shortcut: Some(value.into()),
                voice: None,
            },
        )
        .unwrap();
        drop(engine);
        assert_eq!(
            preferences(&open()).unwrap().shortcut.as_deref(),
            Some(value)
        );
    }

    #[test]
    fn failed_rebind_preserves_old_key_and_disable_unregisters() {
        use std::cell::RefCell;
        let old = parse("CommandOrControl+Shift+Space").unwrap();
        let new = parse("Alt+Shift+G").unwrap();
        let active = AtomicU32::new(old.id());
        let keys = RefCell::new(vec![old]);
        let register = |key| {
            keys.borrow_mut().push(key);
            Ok(())
        };
        let release = |key| {
            keys.borrow_mut().retain(|k| *k != key);
            Ok(())
        };
        assert!(rebind(
            &active,
            Some(old),
            Some(new),
            |_| Err(CONFLICT.into()),
            release,
            || panic!()
        )
        .is_err());
        assert_eq!(keys.borrow().as_slice(), [old]);
        assert!(
            rebind(&active, Some(old), Some(new), register, release, || Err(
                DATABASE.into()
            ))
            .is_err()
        );
        assert_eq!(keys.borrow().as_slice(), [old]);
        assert_eq!(active.load(Ordering::Acquire), old.id());
        rebind(&active, Some(old), Some(new), register, release, || Ok(())).unwrap();
        assert_eq!(keys.borrow().as_slice(), [new]);
        rebind(&active, Some(new), None, register, release, || Ok(())).unwrap();
        assert!(keys.borrow().is_empty());
        assert_eq!(active.load(Ordering::Acquire), 0);
    }
}
