//! Installed programs have a different identity from provider accounts.
//! Manual PTYs run with the user's own login. Delegation has no login, no
//! inherited environment, no workspace access and no network or tool loop.
pub(crate) mod process;
mod sandbox;
mod terminal;
#[cfg(test)]
mod tests;
use crate::{
    chat::tools,
    checkouts::{self, Checkout},
    engine::Engine,
    mcp, strict_json,
};
pub(crate) use process::command;
use process::Outcome;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};
use tauri::{AppHandle, Manager};
pub(crate) use terminal::*;
use tokio::{process::Command, sync::watch};

const STALE: &str = "The checkout, permissions or agent changed. Check capabilities again.";
const MISSING: &str = "Executable unavailable. Set a trusted absolute path in Settings.";
const RESTRICTED:&str="This program cannot enforce a single local request without tools. Use a model with approved native tools.";
const UNCHECKED: &str = "Check the custom agent in the checkout panel before delegating.";
const UNKNOWN: &str = "Login unknown · verify in the terminal";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Plan {
    pub id: String,
    pub label: String,
    pub identity: String,
    pub program: String,
    pub args: Vec<String>,
    version: String,
    fingerprint: String,
    method: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Inspection {
    plan: Plan,
    checkout: String,
    path: String,
    policy: i64,
    snapshot: String,
    settings: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    inspected: Inspection,
    headless: bool,
    structured: bool,
    restricted: bool,
    cancellation: bool,
    resume: bool,
    limitation: String,
}

fn environment(login: bool) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    // Drop empty/relative path entries, shell startup variables, runtime
    // injectors, proxies, agent sockets and all credential variables.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<_> = std::env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .collect();
    #[cfg(unix)]
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    if login {
        if let Some(home) = dirs::home_dir() {
            dirs.push(home.join(".local/bin"));
            dirs.push(home.join(".volta/bin"));
            env.insert("HOME".into(), home.to_string_lossy().into_owned());
        }
    }
    if let Ok(path) = std::env::join_paths(dirs) {
        env.insert("PATH".into(), path.to_string_lossy().into_owned());
    }
    #[cfg(windows)]
    for name in [
        "SystemRoot",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
    ] {
        if (login || matches!(name, "SystemRoot" | "TEMP" | "TMP")) && std::env::var(name).is_ok() {
            env.insert(name.into(), std::env::var(name).unwrap_or_default());
        }
    }
    env
}

fn resolve(id: &str, bin: Option<&str>) -> Result<String, String> {
    let name = bin.filter(|b| !b.trim().is_empty()).unwrap_or(match id {
        "claude-code" => "claude",
        "codex" | "gemini" => id,
        _ => "",
    });
    let path = Path::new(name);
    if path.is_absolute() {
        return Ok(name.to_owned());
    }
    if name.is_empty() || id == "custom" || path.components().count() != 1 {
        return Err(MISSING.into());
    }
    let mut executable = PathBuf::from(name);
    if cfg!(windows) && executable.extension().is_none() {
        executable.set_extension("exe");
    }
    let path = environment(true).remove("PATH").ok_or(MISSING)?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(&executable))
        .find(|p| p.is_file())
        .and_then(|p| p.to_str().map(str::to_owned))
        .ok_or_else(|| MISSING.into())
}

fn plan(engine: &Engine, id: &str, cwd: &Path) -> Result<Plan, String> {
    let label = match id {
        "claude-code" => "Claude Code",
        "gemini" => "Gemini",
        "codex" => "Codex",
        "custom" => "Custom",
        _ => return Err(MISSING.into()),
    };
    let (mut config, warning) = engine.read_config();
    if warning.is_some() {
        return Err("Fix agent settings before launching.".into());
    }
    let config = config.agents.remove(id).unwrap_or_default();
    let program = resolve(id, config.bin.as_deref())?;
    mcp::validate_agent_args(Some(&program), &config.args)?;
    // A PTY resolves file arguments from the checkout, unlike an MCP server
    // which starts beside its executable. Git snapshots omit ignored scripts.
    let server = mcp::Server {
        endpoint: program.clone(),
        args: config.args.clone(),
        env: BTreeMap::new(),
        secret_env: None,
    };
    server.validate().map_err(|_| MISSING)?;
    let mut hash = Sha256::new();
    hash.update(serde_json::to_vec(&server).map_err(|_| MISSING)?);
    mcp::hash_launch(&mut hash, &program, &config.args, cwd).map_err(|_| MISSING)?;
    let fingerprint = format!("{:x}", hash.finalize());
    Ok(Plan {
        id: id.into(),
        label: label.into(),
        identity: UNKNOWN.into(),
        program,
        args: config.args,
        version: "Unknown".into(),
        fingerprint,
        method: "Manual terminal".into(),
    })
}

fn current(engine: &Engine, chat: &str) -> Result<(Checkout, i64), String> {
    let db = engine.db.lock().map_err(|_| STALE)?;
    tools::allow_agent(&db, chat)?;
    let c = checkouts::selected(&db, chat)?.ok_or(STALE)?;
    let policy = db
        .query_row("SELECT policy FROM local_profile", [], |r| r.get(0))
        .map_err(|_| STALE)?;
    Ok((c, policy))
}

fn settings(c: &Checkout) -> Vec<String> {
    let mut files = vec![];
    for name in [
        ".claude",
        ".codex",
        ".gemini",
        ".mcp.json",
        ".agents",
        "AGENTS.md",
        "GEMINI.md",
        "CLAUDE.md",
        ".env",
        "node_modules/.bin",
    ] {
        match std::fs::symlink_metadata(Path::new(&c.path).join(name)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => files.push(name.to_owned()),
        }
    }
    if std::fs::read_dir(Path::new(&c.common).join("hooks")).is_ok_and(|mut files| {
        files.any(|f| !f.is_ok_and(|e| e.file_name().to_string_lossy().ends_with(".sample")))
    }) {
        files.push("Git hooks".into());
    }
    if checkouts::git(
        c,
        &[
            "config",
            "--local",
            "--no-includes",
            "--get",
            "core.hooksPath",
        ],
    )
    .is_ok()
    {
        files.push("Custom hooks path".into());
    }
    files
}

fn inspect(engine: &Engine, chat: &str, id: &str) -> Result<Inspection, String> {
    let (c, policy) = current(engine, chat)?;
    Ok(Inspection {
        plan: plan(engine, id, Path::new(&c.path))?,
        policy,
        settings: settings(&c),
        snapshot: checkouts::snapshot(&c)?,
        checkout: c.id,
        path: c.path,
    })
}

#[tauri::command]
pub(crate) async fn inspect_agent(
    app: AppHandle,
    chat: String,
    id: String,
) -> Result<Inspection, String> {
    tauri::async_runtime::spawn_blocking(move || inspect(&app.state::<Engine>(), &chat, &id))
        .await
        .map_err(|_| STALE)?
}

// Use actual help text. Version alone never confers a permission. Probe
// commands have fixed arguments and run outside the repository.
async fn cli(plan: &Plan, args: &[&str]) -> Result<Option<String>, String> {
    let cwd =
        tempfile::tempdir().map_err(|_| "Could not prepare a private directory for this check.")?;
    let mut cmd = Command::new(&plan.program);
    cmd.args(args)
        .current_dir(cwd.path())
        .env_clear()
        .envs(environment(true));
    let (_stop, rx) = watch::channel(false);
    let result = process::run(cmd, b"", rx, |_| {}, 64 * 1024, Duration::from_secs(8)).await;
    if result.uncertain {
        return Err(result.text);
    }
    Ok(result.success.then_some(result.text))
}

fn display(value: &str) -> Option<String> {
    (!value.trim().is_empty()
        && value.len() <= 128
        && !value.chars().any(char::is_control)
        && mcp::redacted(value.to_owned(), None, None) == value)
        .then(|| value.trim().to_owned())
}

fn login(id: &str, status: &str) -> Option<String> {
    match id {
        "claude-code" => {
            let v = strict_json::parse(status.as_bytes()).ok()?;
            if !v["loggedIn"].as_bool()? {
                return Some("Signed out".into());
            }
            Some(
                v["email"]
                    .as_str()
                    .and_then(display)
                    .unwrap_or_else(|| "Claude CLI login".into()),
            )
        }
        "codex" if status.contains("ChatGPT") => Some("ChatGPT CLI login".into()),
        "codex" if status.contains("Logged in") => Some("Codex CLI login".into()),
        _ => None,
    }
}

fn local_command(program: &str, arg: &str) -> Result<Command, String> {
    let program = Path::new(program).canonicalize().map_err(|_| MISSING)?;
    let mut cmd = sandbox::restricted(program.to_str().ok_or(MISSING)?)?;
    cmd.arg(arg).env_clear();
    Ok(cmd)
}

fn local_plan(p: &Plan, response: &str) -> Option<Plan> {
    let v = strict_json::parse(response.as_bytes()).ok()?;
    if p.id != "custom"
        || !p.args.is_empty()
        || v["protocol"] != "uaw-local-1"
        || v["requests"] != 1
        || v["tools"] != json!([])
        || v["hooks"] != false
        || v["discovery"] != false
    {
        return None;
    }
    Some(Plan {
        version: display(v["version"].as_str()?)?,
        identity: display(v["identity"].as_str()?)?,
        args: vec!["--uaw-once".into()],
        method: "Local JSON · one request · selected text only · no files, tools or network".into(),
        label: "Local agent".into(),
        ..p.clone()
    })
}

async fn capabilities<F: std::future::Future<Output = Result<(), String>> + Send>(
    inspected: Inspection,
    revalidate: impl Fn() -> F + Send,
) -> Result<Report, String> {
    let mut report = Report {
        inspected,
        headless: false,
        structured: false,
        restricted: false,
        cancellation: true,
        resume: false,
        limitation: RESTRICTED.into(),
    };
    let p = &mut report.inspected.plan;
    if p.id == "custom" {
        if p.args.is_empty() {
            let Ok(cmd) = local_command(&p.program, "--uaw-capabilities") else {
                report.limitation = sandbox::UNAVAILABLE.into();
                return Ok(report);
            };
            let (_stop, rx) = watch::channel(false);
            let result = process::run(cmd, b"", rx, |_| {}, 4096, Duration::from_secs(5)).await;
            if result.uncertain {
                return Err(result.text);
            }
            if result.success {
                if let Some(local) = local_plan(p, &result.text) {
                    *p = local;
                    report.headless = true;
                    report.structured = true;
                    report.restricted = true;
                    report.limitation = "Delegation receives only the reviewed text. Hard spending caps are unavailable.".into();
                }
            }
        }
        return Ok(report);
    }
    if let Some(version) = cli(p, &["--version"]).await?.and_then(|s| {
        s.lines().find_map(|l| {
            l.split_whitespace()
                .find(|v| {
                    v.split('.').count() == 3 && v.chars().all(|c| c.is_ascii_digit() || c == '.')
                })
                .and_then(display)
        })
    }) {
        p.version = version;
    }
    let codex = p.id == "codex";
    let options = if codex {
        &["exec", "--help"][..]
    } else {
        &["--help"][..]
    };
    revalidate().await?;
    let help = cli(p, options).await?.unwrap_or_default();
    report.headless = help.contains(match p.id.as_str() {
        "codex" => "codex exec",
        "gemini" => "--prompt",
        _ => "--print",
    });
    report.structured = if codex {
        help.contains("--json")
    } else {
        help.contains("--output-format") && help.contains("json")
    };
    report.resume = help.contains("resume");
    let status_args: &[&str] = match p.id.as_str() {
        "claude-code" => &["auth", "status", "--json"],
        "codex" => &["login", "status"],
        _ => &[],
    };
    if !status_args.is_empty() {
        revalidate().await?;
        p.identity = cli(p, status_args)
            .await?
            .and_then(|s| login(&p.id, &s))
            .unwrap_or_else(|| UNKNOWN.into());
    }
    Ok(report)
}

#[tauri::command]
pub(crate) async fn probe_agent(
    app: AppHandle,
    chat: String,
    inspection: Inspection,
    trusted: bool,
) -> Result<Report, String> {
    if !trusted {
        return Err("Review and trust this executable before checking it.".into());
    }
    // Checking login is a separate invocation. Re-pin before every probe so
    // an intervening policy edit or executable replacement stops the sequence.
    let revalidate = || async {
        if inspect_agent(app.clone(), chat.clone(), inspection.plan.id.clone()).await? != inspection
        {
            return Err(STALE.to_owned());
        }
        Ok(())
    };
    revalidate().await?;
    let report = capabilities(inspection.clone(), &revalidate).await?;
    revalidate().await?;
    let engine = app.state::<Engine>();
    engine.agents.remember(&chat, &inspection, &report)?;
    Ok(report)
}

pub(crate) fn prepare(engine: &Engine, id: &str, checkout: &Checkout) -> Result<Plan, String> {
    if id != "custom" {
        return Err(RESTRICTED.into());
    }
    let verified = engine.agents.local()?;
    recheck(engine, &verified, checkout)?;
    Ok(verified)
}

// A worker can only use the previously probed, sandboxed one-shot identity.
// Never probe CLI login or use credentials as part of a scheduled wake.
pub(crate) fn recheck(engine: &Engine, verified: &Plan, checkout: &Checkout) -> Result<(), String> {
    if verified.id != "custom" || verified.args != ["--uaw-once"] {
        return Err(RESTRICTED.into());
    }
    let fresh = plan(engine, "custom", Path::new(&checkout.path))?;
    if fresh.fingerprint != verified.fingerprint
        || fresh.program != verified.program
        || !fresh.args.is_empty()
    {
        return Err(STALE.into());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    text: String,
    input: Option<u64>,
    output: Option<u64>,
    cost: Option<f64>,
}

fn reply(response: &str) -> Option<Outcome> {
    let result: Reply = serde_json::from_str(response).ok()?;
    if result.text.trim().is_empty()
        || result.text.len() > 32768
        || result.cost.is_some_and(|v| !v.is_finite() || v < 0.)
        || mcp::redacted(result.text.clone(), None, None) != result.text
    {
        return None;
    }
    Some(Outcome {
        success: true,
        text: result.text,
        input: result.input,
        output: result.output,
        cost: result.cost,
        ..Outcome::default()
    })
}

pub(crate) async fn delegate(
    engine: &Engine,
    plan: &Plan,
    c: &Checkout,
    prompt: &str,
    cancel: watch::Receiver<bool>,
    progress: impl FnMut(&str) + Send,
    authorize: impl FnOnce() -> Result<(), String> + Send,
) -> Outcome {
    if recheck(engine, plan, c).is_err()
        || (!engine.headless() && prepare(engine, &plan.id, c).as_ref() != Ok(plan))
    {
        return Outcome::failed(STALE);
    }
    let Ok(cmd) = local_command(&plan.program, "--uaw-once") else {
        return Outcome::failed(sandbox::UNAVAILABLE);
    };
    let message = format!("{}\n", json!({"prompt":prompt}));
    if authorize().is_err() {
        return Outcome::failed(STALE);
    }
    let result = process::run(
        cmd,
        message.as_bytes(),
        cancel,
        progress,
        40 * 1024,
        Duration::from_secs(3600),
    )
    .await;
    if result.uncertain {
        return result;
    }
    if result.success {
        if let Some(outcome) = reply(&result.text) {
            return outcome;
        }
    }
    Outcome::failed("No valid agent result. Check the installation and use a model with native tools if needed.")
}
