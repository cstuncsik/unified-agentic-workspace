//! User configuration (`<profile>/config.json`): per-PTY-agent binary/args
//! and terminal theme/font-size. Every function here is pure or path-parameterized
//! (no `AppHandle`, no `$SHELL`/env reads) so it is unit-testable + parallel-safe;
//! the engine supplies the profile path.

use std::collections::BTreeMap;
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;

use serde_json::Value;

/// Config `agents.<id>` is honored ONLY for these PTY adapters. Any other id
/// (the SDK adapter `claude-agent-sdk`, or a typo) is dropped on parse — the SDK
/// adapter injects the API key, so its program/args must never come from config.
pub const PTY_AGENT_IDS: &[&str] = &["claude-code", "codex", "gemini", "custom"];
pub const DEFAULT_FONT_SIZE: u16 = 13;
const MAX_BYTES: u64 = 64 * 1024;

pub const FONT_SIZE_RANGE: std::ops::RangeInclusive<u64> = 6..=72;
pub fn valid_font_size(n: u64) -> bool {
    FONT_SIZE_RANGE.contains(&n)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentConfig {
    pub bin: Option<String>,
    pub args: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TerminalConfig {
    pub font_size: u16,
    pub theme: BTreeMap<String, String>,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            font_size: DEFAULT_FONT_SIZE,
            theme: default_theme(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Config {
    pub agents: BTreeMap<String, AgentConfig>,
    pub terminal: TerminalConfig,
}

/// Vivid default palette (VS Code Dark+ terminal). camelCase xterm `ITheme` keys.
/// Kept in sync with the JS seed in `src/stores/appConfig.ts`.
pub fn default_theme() -> BTreeMap<String, String> {
    [
        ("background", "#000000"),
        ("foreground", "#cccccc"),
        ("cursor", "#ffffff"),
        ("black", "#000000"),
        ("red", "#cd3131"),
        ("green", "#0dbc79"),
        ("yellow", "#e5e510"),
        ("blue", "#2472c8"),
        ("magenta", "#bc3fbc"),
        ("cyan", "#11a8cd"),
        ("white", "#e5e5e5"),
        ("brightBlack", "#666666"),
        ("brightRed", "#f14c4c"),
        ("brightGreen", "#23d18b"),
        ("brightYellow", "#f5f543"),
        ("brightBlue", "#3b8eea"),
        ("brightMagenta", "#d670d6"),
        ("brightCyan", "#29b8db"),
        ("brightWhite", "#ffffff"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

/// Program to spawn: `UAW_AGENT_BIN` (env, passed in) > config `bin` > adapter default.
/// A set-but-empty/whitespace value at either tier is ignored (falls through).
#[cfg(test)]
pub fn pick_program(env_override: Option<&str>, cfg_bin: Option<&str>, default: &str) -> String {
    for v in [env_override, cfg_bin].into_iter().flatten() {
        if !v.trim().is_empty() {
            return v.to_string();
        }
    }
    default.to_string()
}

/// Spawn argv: adapter base args, then config extra args (owned, order preserved).
#[cfg(test)]
pub fn spawn_args(base: &[&str], cfg_args: &[String]) -> Vec<String> {
    base.iter()
        .map(|s| s.to_string())
        .chain(cfg_args.iter().cloned())
        .collect()
}

/// Parse config JSON leniently: valid JSON object → extract known fields, bad
/// fields silently default (no warning); non-JSON / non-object → all defaults +
/// a DATALESS warning (line/col only — never echo the input, which may hold a
/// secret the user pasted). Unknown keys ignored; `agents` restricted to PTY ids.
pub fn parse(contents: &str) -> (Config, Option<String>) {
    let value: Value = match serde_json::from_str(contents) {
        Ok(v) => v,
        Err(e) => {
            return (
                Config::default(),
                Some(format!(
                    "config.json is invalid (line {}, col {}); using defaults.",
                    e.line(),
                    e.column()
                )),
            );
        }
    };
    let Some(obj) = value.as_object() else {
        return (
            Config::default(),
            Some("config.json must be a JSON object; using defaults.".to_string()),
        );
    };

    let mut cfg = Config::default();

    if let Some(agents) = obj.get("agents").and_then(Value::as_object) {
        for id in PTY_AGENT_IDS {
            if let Some(a) = agents.get(*id).and_then(Value::as_object) {
                let bin = a.get("bin").and_then(Value::as_str).map(str::to_string);
                let args = a
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                cfg.agents
                    .insert((*id).to_string(), AgentConfig { bin, args });
            }
        }
    }

    if let Some(term) = obj.get("terminal").and_then(Value::as_object) {
        if let Some(fs) = term.get("fontSize").and_then(Value::as_u64) {
            if valid_font_size(fs) {
                cfg.terminal.font_size = fs as u16;
            }
        }
        if let Some(theme) = term.get("theme").and_then(Value::as_object) {
            for (k, v) in theme {
                if let Some(s) = v.as_str() {
                    cfg.terminal.theme.insert(k.clone(), s.to_string());
                }
            }
        }
    }

    (cfg, None)
}

enum ReadErr {
    NotRegular,
    TooLarge,
    Unreadable,
}

impl ReadErr {
    fn msg(&self) -> &'static str {
        match self {
            ReadErr::NotRegular => "must be a regular file",
            ReadErr::TooLarge => "is too large",
            ReadErr::Unreadable => "is unreadable",
        }
    }
}

/// Guarded open+read shared by the read and save paths (each maps the outcome to
/// its own fail-soft/fail-closed semantics). `Ok(None)` (absent) ONLY on NotFound —
/// any other stat/open error is `Unreadable`, so a transient failure can never be
/// mistaken for first-run. Symlinks are refused at open time (`O_NOFOLLOW` on
/// unix) and type/size are checked on the opened handle, so the guards can't race
/// a file swap; the `symlink_metadata` pre-check covers non-unix.
fn read_guarded(path: &Path) -> Result<Option<String>, ReadErr> {
    use std::io::{ErrorKind, Read};
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => return Err(ReadErr::NotRegular),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ReadErr::Unreadable),
        Ok(_) => {}
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    let mut f = match opts.open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ReadErr::Unreadable),
    };
    let meta = f.metadata().map_err(|_| ReadErr::Unreadable)?;
    if !meta.is_file() {
        return Err(ReadErr::NotRegular);
    }
    if meta.len() > MAX_BYTES {
        return Err(ReadErr::TooLarge);
    }
    let mut s = String::new();
    f.read_to_string(&mut s).map_err(|_| ReadErr::Unreadable)?;
    Ok(Some(s))
}

/// Read + parse the config at `path`. Impure (fs) but path-parameterized so it is
/// testable with real tempfiles (no `AppHandle`). Fail-safe: absent or blank → defaults,
/// NO warning (first-run silence); symlink / non-regular / oversize / unreadable →
/// defaults + a dataless warning; regular file → `parse`.
pub fn read_config_at(path: &Path) -> (Config, Option<String>) {
    match read_guarded(path) {
        Ok(None) => (Config::default(), None), // absent
        Ok(Some(s)) if s.trim().is_empty() => (Config::default(), None),
        Ok(Some(s)) => parse(&s),
        Err(e) => (
            Config::default(),
            Some(format!("config.json {}; using defaults.", e.msg())),
        ),
    }
}

/// One agent's editable fields — Serialize (form load) + Deserialize (save).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AgentEdit {
    #[serde(default)]
    pub bin: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
}

/// The Settings save payload. `agents` is a MAP keyed by PTY adapter id (kebab —
/// a fixed struct + rename_all can't represent "claude-code").
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditConfig {
    #[serde(default)]
    pub agents: BTreeMap<String, AgentEdit>,
    pub font_size: u16,
}

/// Project the parsed config into the form's editable shape: all PTY ids
/// (present → file values, absent → empty) + the effective font size.
pub fn edit_view(cfg: &Config) -> (BTreeMap<String, AgentEdit>, u16) {
    let agents = PTY_AGENT_IDS
        .iter()
        .map(|id| {
            let a = cfg.agents.get(*id);
            (
                (*id).to_string(),
                AgentEdit {
                    bin: a.and_then(|a| a.bin.clone()),
                    args: a.map(|a| a.args.clone()).unwrap_or_default(),
                },
            )
        })
        .collect();
    (agents, cfg.terminal.font_size)
}

/// Merge the edited fields into the RAW config JSON, preserving `theme` + every
/// unknown key. Pure. Errors (never writes) on a non-object file or bad fontSize.
pub fn merge_edits(raw: &str, edits: &EditConfig) -> Result<String, String> {
    const INVALID: &str =
        "config.json isn't valid JSON — fix it by hand before saving from Settings.";
    let mut root: Value = serde_json::from_str(raw).map_err(|_| INVALID.to_string())?;
    if !root.is_object() {
        return Err(INVALID.to_string());
    }
    if !valid_font_size(edits.font_size as u64) {
        return Err("Font size must be 6–72.".to_string());
    }
    let obj = root.as_object_mut().unwrap();

    let terminal = obj
        .entry("terminal")
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    if !terminal.is_object() {
        *terminal = Value::Object(serde_json::Map::new());
    }
    terminal
        .as_object_mut()
        .unwrap()
        .insert("fontSize".to_string(), Value::from(edits.font_size));

    if let Some(agents) = obj.get_mut("agents") {
        if !agents.is_object() {
            *agents = Value::Object(serde_json::Map::new());
        }
    }
    for (id, edit) in &edits.agents {
        if !PTY_AGENT_IDS.contains(&id.as_str()) {
            continue;
        }
        let bin = edit.bin.as_deref().map(str::trim).filter(|b| !b.is_empty());
        let args: Vec<Value> = edit
            .args
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(Value::from)
            .collect();
        // An all-empty edit for an agent the file doesn't mention writes nothing:
        // this file is hand-edit-first, so saves must not accumulate empty stubs.
        let has_entry = obj
            .get("agents")
            .and_then(Value::as_object)
            .is_some_and(|m| m.contains_key(id.as_str()));
        if bin.is_none() && args.is_empty() && !has_entry {
            continue;
        }
        let agents_obj = obj
            .entry("agents")
            .or_insert_with(|| Value::Object(serde_json::Map::new()))
            .as_object_mut()
            .unwrap();
        let entry = agents_obj
            .entry(id.clone())
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(serde_json::Map::new());
        }
        let a = entry.as_object_mut().unwrap();
        match bin {
            Some(b) => {
                a.insert("bin".to_string(), Value::from(b));
            }
            None => {
                a.remove("bin");
            }
        }
        if args.is_empty() {
            a.remove("args");
        } else {
            a.insert("args".to_string(), Value::Array(args));
        }
    }

    serde_json::to_string_pretty(&root).map_err(|_| "failed to serialize config".to_string())
}

/// Read the raw config for a save. Same guards as the read path (`read_guarded`)
/// but fail-CLOSED: any guard trip is an `Err` so the save never writes. Absent or
/// blank/whitespace-only → `"{}"` (create-fresh).
pub fn read_config_raw(path: &Path) -> Result<String, String> {
    match read_guarded(path) {
        Ok(None) => Ok("{}".to_string()),
        Ok(Some(s)) => Ok(if s.trim().is_empty() {
            "{}".to_string()
        } else {
            s
        }),
        Err(e) => Err(format!("config.json {}.", e.msg())),
    }
}

/// Write `contents` to `path` atomically. Symlink-safe: a unique O_EXCL temp in
/// the same dir + rename. Creates the parent dir. Removes the temp on any error.
pub fn write_config_atomic(path: &Path, contents: &str) -> Result<(), String> {
    use std::io::Write;
    let parent = path
        .parent()
        .ok_or_else(|| "invalid config path".to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| format!("failed to create config dir: {e}"))?;
    let tmp = parent.join(format!("config.json.{}.tmp", crate::util::new_id()));
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| format!("failed to create temp config: {e}"))?;
    // The rename replaces the file's metadata too — carry over the user's mode
    // (e.g. a hand-tightened 0600) instead of resetting it to the umask default.
    #[cfg(unix)]
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.is_file() {
            let _ = f.set_permissions(meta.permissions());
        }
    }
    let res = f
        .write_all(contents.as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|e| format!("failed to write config: {e}"))
        .and_then(|_| {
            std::fs::rename(&tmp, path).map_err(|e| format!("failed to replace config: {e}"))
        });
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Full save at a path (path-parameterized → tempfile-testable, no AppHandle):
/// guarded read → merge → size cap → atomic write → re-read the merged terminal
/// config. The cap keeps the invariant that a successful save yields an effective
/// config: without it a save could write a file the read path refuses (defaults +
/// discarded warning behind an "OK").
pub fn save_at(path: &Path, edits: &EditConfig) -> Result<TerminalConfig, String> {
    let raw = read_config_raw(path)?;
    let merged = merge_edits(&raw, edits)?;
    if merged.len() as u64 > MAX_BYTES {
        return Err("config.json would exceed 64 KiB; shorten the args.".to_string());
    }
    for edit in edits.agents.values() {
        crate::mcp::validate_agent_args(edit.bin.as_deref(), &edit.args)?;
    }
    write_config_atomic(path, &merged)?;
    let (cfg, _warning) = read_config_at(path); // cap above makes a warning here unreachable
    Ok(cfg.terminal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("uaw-cfg-{}-{name}", crate::util::new_id()))
    }

    fn ed(font_size: u16, agents: &[(&str, Option<&str>, &[&str])]) -> EditConfig {
        EditConfig {
            font_size,
            agents: agents
                .iter()
                .map(|(id, bin, args)| {
                    (
                        id.to_string(),
                        AgentEdit {
                            bin: bin.map(str::to_string),
                            args: args.iter().map(|s| s.to_string()).collect(),
                        },
                    )
                })
                .collect(),
        }
    }
    fn merged(raw: &str, edits: &EditConfig) -> Value {
        serde_json::from_str(&merge_edits(raw, edits).unwrap()).unwrap()
    }

    #[test]
    fn merge_preserves_theme_unknown_and_non_pty_and_sets_edits() {
        let raw = r##"{
          "theme_note":"keep me",
          "agents":{"codex":{"bin":"/old","extra":"keepInAgent"},"claude-agent-sdk":{"bin":"/sdk"}},
          "terminal":{"theme":{"background":"#123456"},"note":"keepInTerminal"}
        }"##;
        let v = merged(raw, &ed(20, &[("codex", Some("/new"), &["--x"])]));
        assert_eq!(v["terminal"]["fontSize"], 20);
        assert_eq!(v["terminal"]["theme"]["background"], "#123456");
        assert_eq!(v["terminal"]["note"], "keepInTerminal");
        assert_eq!(v["theme_note"], "keep me");
        assert_eq!(v["agents"]["codex"]["bin"], "/new");
        assert_eq!(v["agents"]["codex"]["args"][0], "--x");
        assert_eq!(v["agents"]["codex"]["extra"], "keepInAgent");
        assert_eq!(v["agents"]["claude-agent-sdk"]["bin"], "/sdk");
    }

    #[test]
    fn merge_whitelist_ignores_sdk_id_in_payload() {
        let v = merged("{}", &ed(13, &[("claude-agent-sdk", Some("/evil"), &[])]));
        assert!(v.get("agents").is_none() || v["agents"].get("claude-agent-sdk").is_none());
    }

    #[test]
    fn merge_guards_nested_non_objects_without_panic() {
        for raw in [
            r#"{"terminal":5}"#,
            r#"{"agents":[]}"#,
            r#"{"agents":{"codex":5}}"#,
        ] {
            let v = merged(raw, &ed(14, &[("codex", Some("/c"), &["--a"])]));
            assert_eq!(v["terminal"]["fontSize"], 14);
            assert_eq!(v["agents"]["codex"]["bin"], "/c");
        }
    }

    #[test]
    fn merge_bin_empty_removes_key_args_trim_drop() {
        let v = merged(
            r#"{"agents":{"codex":{"bin":"/old"}}}"#,
            &ed(13, &[("codex", Some("   "), &["--a", "  ", " b c "])]),
        );
        assert!(v["agents"]["codex"].get("bin").is_none());
        assert_eq!(
            v["agents"]["codex"]["args"],
            serde_json::json!(["--a", "b c"])
        );
    }

    #[test]
    fn merge_rejects_bad_fontsize_and_non_object() {
        assert!(merge_edits("{}", &ed(5, &[])).is_err());
        assert!(merge_edits("{}", &ed(73, &[])).is_err());
        assert!(merge_edits("6", &ed(6, &[])).is_err());
        assert!(merge_edits("[1,2]", &ed(6, &[])).is_err());
        assert!(merge_edits("{ not json", &ed(6, &[])).is_err());
        assert!(merge_edits("{}", &ed(6, &[])).is_ok());
        assert!(merge_edits("{}", &ed(72, &[])).is_ok());
    }

    #[test]
    fn edit_view_projects_all_three_ids() {
        let (cfg, _) = parse(r#"{"agents":{"codex":{"bin":"/c","args":["-x"]}}}"#);
        let (agents, fs) = edit_view(&cfg);
        assert_eq!(fs, DEFAULT_FONT_SIZE);
        assert_eq!(agents["codex"].bin.as_deref(), Some("/c"));
        assert_eq!(agents["claude-code"].bin, None);
        assert!(agents["gemini"].args.is_empty());
        assert_eq!(agents.len(), 4);
        assert_eq!(agents["custom"].bin, None);
    }

    #[test]
    fn read_absent_file_defaults_no_warning() {
        let (cfg, w) = read_config_at(&tmp_path("absent.json"));
        assert_eq!(cfg.terminal.font_size, DEFAULT_FONT_SIZE);
        assert!(w.is_none());
    }

    #[test]
    fn blank_config_can_be_edited_but_invalid_json_warns() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        for input in ["", "  \n"] {
            std::fs::write(&path, input).unwrap();
            let (cfg, warning) = read_config_at(&path);
            assert!(warning.is_none());
            assert_eq!(cfg.terminal.font_size, DEFAULT_FONT_SIZE);
        }
        std::fs::write(&path, "{").unwrap();
        assert!(read_config_at(&path).1.is_some());
    }

    #[test]
    fn read_valid_file_applies_and_no_warning() {
        let p = tmp_path("valid.json");
        std::fs::write(&p, r#"{"terminal":{"fontSize":20}}"#).unwrap();
        let (cfg, w) = read_config_at(&p);
        let _ = std::fs::remove_file(&p);
        assert_eq!(cfg.terminal.font_size, 20);
        assert!(w.is_none());
    }

    #[test]
    fn read_oversize_file_defaults_plus_warning() {
        let p = tmp_path("big.json");
        std::fs::write(&p, "x".repeat((MAX_BYTES + 1) as usize)).unwrap();
        let (cfg, w) = read_config_at(&p);
        let _ = std::fs::remove_file(&p);
        assert_eq!(cfg.terminal.font_size, DEFAULT_FONT_SIZE);
        assert!(w.unwrap().contains("too large"));
    }

    #[test]
    fn read_unreadable_file_defaults_plus_warning() {
        let p = tmp_path("unreadable.json");
        std::fs::write(&p, [0xffu8, 0xfe]).unwrap();
        let (cfg, w) = read_config_at(&p);
        let _ = std::fs::remove_file(&p);
        assert_eq!(cfg.terminal.font_size, DEFAULT_FONT_SIZE);
        assert!(w.unwrap().contains("unreadable"));
    }

    #[test]
    #[cfg(unix)]
    fn read_symlink_is_refused() {
        let target = tmp_path("target.json");
        std::fs::write(&target, r#"{"terminal":{"fontSize":20}}"#).unwrap();
        let link = tmp_path("link.json");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let (cfg, w) = read_config_at(&link);
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_file(&target);
        assert_eq!(cfg.terminal.font_size, DEFAULT_FONT_SIZE); // NOT 20 — symlink refused
        assert!(w.unwrap().contains("regular file"));
    }

    #[test]
    fn pick_program_precedence() {
        assert_eq!(pick_program(Some("/env"), Some("/cfg"), "def"), "/env");
        assert_eq!(pick_program(None, Some("/cfg"), "def"), "/cfg");
        assert_eq!(pick_program(None, None, "def"), "def");
    }

    #[test]
    fn pick_program_ignores_empty_and_whitespace_at_both_tiers() {
        assert_eq!(pick_program(Some("  "), Some("/cfg"), "def"), "/cfg");
        assert_eq!(pick_program(None, Some(""), "def"), "def");
        assert_eq!(pick_program(Some(""), Some("   "), "def"), "def");
    }

    #[test]
    fn spawn_args_appends_after_a_nonempty_base_in_order() {
        let cfg = vec!["--model".to_string(), "sonnet".to_string()];
        assert_eq!(
            spawn_args(&["--foo"], &cfg),
            vec!["--foo", "--model", "sonnet"]
        );
        assert_eq!(spawn_args(&[], &cfg), vec!["--model", "sonnet"]);
        assert_eq!(spawn_args(&["--foo"], &[]), vec!["--foo"]);
    }

    #[test]
    fn parse_bad_json_all_defaults_plus_warning() {
        let (cfg, w) = parse("{ not json");
        assert_eq!(cfg.terminal.font_size, DEFAULT_FONT_SIZE);
        assert!(cfg.agents.is_empty());
        assert!(w.unwrap().contains("using defaults"));
    }

    #[test]
    fn parse_non_object_top_level_defaults_plus_warning() {
        let (cfg, w) = parse("[1,2,3]");
        assert_eq!(cfg.terminal.font_size, DEFAULT_FONT_SIZE);
        assert!(w.unwrap().contains("must be a JSON object"));
    }

    #[test]
    fn parse_lenient_one_bad_field_keeps_the_good_ones_no_warning() {
        let (cfg, w) =
            parse(r#"{"agents":{"codex":{"args":["-x"]}},"terminal":{"fontSize":"big"}}"#);
        assert_eq!(
            cfg.agents.get("codex").unwrap().args,
            vec!["-x".to_string()]
        );
        assert_eq!(cfg.terminal.font_size, DEFAULT_FONT_SIZE);
        assert!(w.is_none());
    }

    #[test]
    fn parse_font_size_bounds() {
        for bad in ["5", "73", "0", "-1", "12.5", "\"big\""] {
            let (cfg, _) = parse(&format!(r#"{{"terminal":{{"fontSize":{bad}}}}}"#));
            assert_eq!(
                cfg.terminal.font_size, DEFAULT_FONT_SIZE,
                "fontSize {bad} should default"
            );
        }
        for ok in [6u16, 13, 72] {
            let (cfg, _) = parse(&format!(r#"{{"terminal":{{"fontSize":{ok}}}}}"#));
            assert_eq!(cfg.terminal.font_size, ok);
        }
    }

    #[test]
    fn parse_theme_partial_merge_drops_non_strings_keeps_defaults() {
        let (cfg, _) =
            parse(r##"{"terminal":{"theme":{"background":"#123456","red":42,"custom":"#abc"}}}"##);
        assert_eq!(cfg.terminal.theme.get("background").unwrap(), "#123456");
        assert_eq!(cfg.terminal.theme.get("green").unwrap(), "#0dbc79");
        assert_eq!(cfg.terminal.theme.get("red").unwrap(), "#cd3131"); // non-string dropped, default kept
        assert_eq!(cfg.terminal.theme.get("custom").unwrap(), "#abc");
    }

    #[test]
    fn parse_agents_whitelist_excludes_sdk_and_unknown_ids() {
        let (cfg, _) = parse(
            r#"{"agents":{"claude-agent-sdk":{"bin":"/evil"},"nope":{"bin":"/x"},"codex":{"bin":"/ok"}}}"#,
        );
        assert!(!cfg.agents.contains_key("claude-agent-sdk"));
        assert!(!cfg.agents.contains_key("nope"));
        assert_eq!(cfg.agents.get("codex").unwrap().bin.as_deref(), Some("/ok"));
    }

    #[test]
    fn parse_agents_args_drops_non_strings() {
        let (cfg, _) = parse(r#"{"agents":{"codex":{"args":["--x",42,"--y"]}}}"#);
        assert_eq!(
            cfg.agents.get("codex").unwrap().args,
            vec!["--x".to_string(), "--y".to_string()],
        );
    }

    #[test]
    fn save_at_writes_merged_and_preserves_theme_leaves_no_tmp() {
        // Own subdirectory: the shared OS temp dir sees other tests' (and killed
        // runs') config.json.*.tmp files, which would make the leftover scan flaky.
        let dir = std::env::temp_dir().join(format!("uaw-cfg-save-{}", crate::util::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("config.json");
        std::fs::write(&p, r##"{"terminal":{"theme":{"background":"#abcdef"}}}"##).unwrap();
        let tc = save_at(&p, &ed(18, &[("codex", Some("/c"), &["--a"])])).unwrap();
        assert_eq!(tc.font_size, 18);
        assert_eq!(tc.theme.get("background").unwrap(), "#abcdef");
        let on_disk: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(on_disk["terminal"]["theme"]["background"], "#abcdef");
        assert_eq!(on_disk["agents"]["codex"]["bin"], "/c");
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_at_invalid_raw_errors_and_leaves_file_byte_for_byte_unchanged() {
        let p = tmp_path("save-invalid.json");
        std::fs::write(&p, "{ this is not json").unwrap();
        let before = std::fs::read(&p).unwrap();
        let r = save_at(&p, &ed(20, &[("codex", Some("/c"), &[])]));
        assert!(r.is_err());
        assert_eq!(std::fs::read(&p).unwrap(), before);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn save_at_absent_or_blank_creates_fresh() {
        let p = tmp_path("save-absent.json");
        let tc = save_at(&p, &ed(16, &[])).unwrap();
        assert_eq!(tc.font_size, 16);
        assert!(p.exists());
        let _ = std::fs::remove_file(&p);

        let p = tmp_path("save-blank.json");
        std::fs::write(&p, " \n\t").unwrap();
        let tc = save_at(&p, &ed(17, &[])).unwrap();
        assert_eq!(tc.font_size, 17);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    #[cfg(unix)]
    fn save_at_symlink_is_refused_and_target_untouched() {
        let target = tmp_path("save-target.json");
        std::fs::write(&target, r#"{"terminal":{"fontSize":20}}"#).unwrap();
        let before = std::fs::read(&target).unwrap();
        let link = tmp_path("save-link.json");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let r = save_at(&link, &ed(16, &[]));
        assert!(r.unwrap_err().contains("regular file"));
        assert_eq!(std::fs::read(&target).unwrap(), before);
        assert!(std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_file(&target);
    }

    #[test]
    fn save_at_oversize_raw_errors_and_leaves_file_unchanged() {
        let p = tmp_path("save-big.json");
        std::fs::write(&p, "x".repeat((MAX_BYTES + 1) as usize)).unwrap();
        let before = std::fs::read(&p).unwrap();
        let r = save_at(&p, &ed(16, &[]));
        assert!(r.unwrap_err().contains("too large"));
        assert_eq!(std::fs::read(&p).unwrap(), before);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn save_at_oversize_merged_errors_and_leaves_file_unchanged() {
        let p = tmp_path("save-grow.json");
        std::fs::write(&p, "{}").unwrap();
        let big = "x".repeat((MAX_BYTES + 1) as usize);
        let r = save_at(&p, &ed(16, &[("codex", None, &[big.as_str()])]));
        assert!(r.unwrap_err().contains("exceed"));
        assert_eq!(std::fs::read(&p).unwrap(), b"{}");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    #[cfg(unix)]
    fn save_at_preserves_file_mode() {
        use std::os::unix::fs::PermissionsExt;
        let p = tmp_path("save-mode.json");
        std::fs::write(&p, "{}").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600)).unwrap();
        save_at(&p, &ed(16, &[])).unwrap();
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn merge_all_empty_edit_writes_no_stub_but_cleans_existing_entry() {
        // No stub: an untouched form for an agent the file doesn't mention.
        let v = merged(
            "{}",
            &ed(
                13,
                &[("codex", None, &[]), ("gemini", Some("  "), &["", " "])],
            ),
        );
        assert!(v.get("agents").is_none());
        // Existing entry: bin/args cleared, unknown keys inside it preserved.
        let v = merged(
            r#"{"agents":{"codex":{"bin":"/old","args":["--x"],"extra":"keep"}}}"#,
            &ed(13, &[("codex", None, &[])]),
        );
        assert!(v["agents"]["codex"].get("bin").is_none());
        assert!(v["agents"]["codex"].get("args").is_none());
        assert_eq!(v["agents"]["codex"]["extra"], "keep");
    }
}
