//! Desktop commands record intent. Only the headless entry can drain the queue.
mod calendar;
mod notify;
pub(crate) mod queue;
mod scheduler;
#[cfg(test)]
mod tests;
mod worker;
use crate::{
    agents,
    chat::{scheduled, tools::Options, Review},
    engine::{Engine, Profile},
    util::new_id,
};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
pub(crate) use worker::recover;

const DB: &str = "Couldn't access automations. Check disk space and reopen UAW.";
pub(crate) const STALE: &str =
    "The destination, permissions or sources changed. Edit the automation and review access again.";
fn sql(_: rusqlite::Error) -> String {
    DB.into()
}
fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
fn encode(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|_| DB.into())
}
pub(crate) fn decode<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, String> {
    serde_json::from_str(value).map_err(|_| STALE.into())
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Mode {
    ReadOnly,
    Ask,
    Preapproved,
    Unrestricted,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Rule {
    pub tool: String,
    pub arguments_text: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Plan {
    pub(crate) name: String,
    pub(crate) prompt: String,
    timing: calendar::Timing,
    notification: notify::Preference,
    pub(crate) chat_id: Option<String>,
    pub(crate) append: bool,
    pub(crate) account_id: String,
    pub(crate) revision: i64,
    pub(crate) model: String,
    pub(crate) agent: Option<String>,
    pub(crate) tools: Options,
    pub(crate) mode: Mode,
    pub(crate) sources: Vec<String>,
    pub(crate) artifact: Option<scheduled::Artifact>,
    pub(crate) rules: Vec<Rule>,
}

#[derive(Serialize)]
pub(crate) struct Schedule {
    id: String,
    version: i64,
    plan: Plan,
    state: String,
    next: Option<i64>,
}
#[derive(Serialize)]
pub(crate) struct Overview {
    schedules: Vec<Schedule>,
    runs: Vec<queue::Occurrence>,
    scheduler: String,
}

#[tauri::command]
pub(crate) async fn list_automations(engine: State<'_, Engine>) -> Result<Overview, String> {
    let scheduler = engine
        .scheduler_status
        .try_lock()
        .map(|s| s.message.clone())
        .unwrap_or_else(|_| "Checking OS scheduling…".into());
    let mut db = engine.connection()?;
    let tx = db.transaction().map_err(sql)?;
    let mut q = tx
        .prepare("SELECT id,version,plan,state,next FROM schedules ORDER BY rowid DESC")
        .map_err(sql)?;
    let schedules = q
        .query_map([], |r| {
            Ok(Schedule {
                id: r.get(0)?,
                version: r.get(1)?,
                plan: serde_json::from_str(&r.get::<_, String>(2)?)
                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
                state: r.get(3)?,
                next: r.get(4)?,
            })
        })
        .map_err(sql)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql)?;
    Ok(Overview {
        schedules,
        runs: queue::list(&tx)?,
        scheduler,
    })
}

#[tauri::command]
pub(crate) async fn inspect_automation(
    engine: State<'_, Engine>,
    plan: Plan,
) -> Result<Review, String> {
    engine.inspect_automation(&plan)
}
impl Engine {
    pub fn inspect_automation(&self, plan: &Plan) -> Result<Review, String> {
        plan.timing.first(now())?;
        plan.notification.validate()?;
        let agent = scheduled::agent(self, plan)?;
        scheduled::inspect(&*self.connection()?, plan, agent.as_ref())
    }

    pub fn create_automation(
        &self,
        plan: Plan,
        review: Review,
        consent: bool,
    ) -> Result<String, String> {
        save(self, None, None, plan, review, consent)
    }
}

fn save(
    engine: &Engine,
    id: Option<String>,
    version: Option<i64>,
    plan: Plan,
    review: Review,
    consent: bool,
) -> Result<String, String> {
    if plan.name.trim().is_empty() || plan.name.len() > 160 {
        return Err("Enter a name up to 160 bytes.".into());
    }
    if plan.mode == Mode::Unrestricted && !consent {
        return Err("Confirm unrestricted access for this automation.".into());
    }
    let next = plan.timing.first(now())?;
    plan.notification.validate()?;
    let agent = scheduled::agent(engine, &plan)?;
    engine.check_rule_secrets(&plan)?;
    let mut db = engine.connection()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql)?;
    let hash = scheduled::grant(&tx, &plan, agent.as_ref(), Some(&review))?;
    let saved = encode(&plan)?;
    let agent = agent.as_ref().map(encode).transpose()?;
    let id = match (id, version) {
        (Some(id), Some(version)) => {
            let changed=tx.execute("UPDATE schedules SET version=version+1,plan=?2,grant_hash=?3,agent=?4,consent=version+1,state='enabled',next=?5 WHERE id=?1 AND version=?6
              AND NOT EXISTS(SELECT 1 FROM occurrences WHERE schedule_id=?1 AND status IN ('waiting','running','approval'))",params![id,saved,hash,agent,next,version]).map_err(sql)?;
            if changed != 1 {
                return Err("Stop pending runs and reload before editing this automation.".into());
            }
            id
        }
        (None, None) => {
            let id = new_id();
            tx.execute("INSERT INTO schedules(id,version,plan,grant_hash,agent,consent,state,next) VALUES(?1,1,?2,?3,?4,1,'enabled',?5)",params![id,saved,hash,agent,next]).map_err(sql)?;
            id
        }
        _ => return Err(STALE.into()),
    };
    tx.commit().map_err(sql)?;
    Ok(id)
}

#[tauri::command]
pub(crate) async fn save_automation(
    engine: State<'_, Engine>,
    id: Option<String>,
    version: Option<i64>,
    plan: Plan,
    review: Review,
    consent: bool,
) -> Result<String, String> {
    let id = save(&engine, id, version, plan, review, consent)?;
    reconcile(&engine, true);
    Ok(id)
}

#[tauri::command]
pub(crate) async fn automation_action(
    engine: State<'_, Engine>,
    id: String,
    action: String,
) -> Result<(), String> {
    queue::change(&engine, &id, &action)?;
    if matches!(action.as_str(), "run" | "retry") {
        wake()?
    }
    if matches!(action.as_str(), "pause" | "disable" | "resume") {
        reconcile(&engine, true)
    }
    Ok(())
}

pub(crate) fn stop_chat(engine: &Engine, run: &str) -> Result<(), String> {
    queue::stop_chat(engine, run)
}

pub(crate) fn wake() -> Result<(), String> {
    use std::process::{Command, Stdio};
    let error = "Could not start the background worker. Reopen UAW and check Automations.";
    let mut cmd = Command::new(std::env::current_exe().map_err(|_| error)?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .arg("--run-due")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| error)?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub(crate) struct Registration {
    desired: Option<bool>,
    message: String,
}

impl Default for Registration {
    fn default() -> Self {
        Self {
            desired: None,
            message: "No active schedules".into(),
        }
    }
}

fn reconcile(engine: &Engine, force: bool) {
    // Serialize changes and read the desired state after taking the mutex.
    // No OS call holds SQLite or blocks polling, cancellation or approvals.
    let Ok(mut status) = engine.scheduler_status.lock() else {
        return;
    };
    let Ok((exists,needed,active))=engine.connection().and_then(|db|db.query_row(
        "SELECT EXISTS(SELECT 1 FROM schedules),
          EXISTS(SELECT 1 FROM schedules WHERE state='enabled') OR EXISTS(SELECT 1 FROM occurrences WHERE status='waiting'),
          EXISTS(SELECT 1 FROM occurrences WHERE status='running')",
        [],|r| Ok((r.get::<_,bool>(0)?,r.get::<_,bool>(1)?,r.get::<_,bool>(2)?))).map_err(sql)) else {return};
    if !exists || (!force && status.desired == Some(needed)) {
        return;
    }
    if active && !needed {
        status.desired = None;
        status.message = "Stopping · Registration will be removed after cleanup".into();
        return;
    }
    status.message = scheduler::reconcile(engine.profile(), needed).unwrap_or_else(|e| e);
    status.desired = Some(needed);
}

pub(crate) fn startup(app: AppHandle) {
    std::thread::spawn(move || {
        let engine = app.state::<Engine>();
        let mut data_version = 0;
        // Observe external commits without owning the worker or reconnecting
        // to its provider. A worker can finish between consecutive samples.
        loop {
            let latest = if let Ok(mut db) = engine.connection() {
                let _ = recover(engine.profile(), &mut db);
                db.query_row("PRAGMA data_version", [], |r| r.get::<_, i64>(0))
                    .unwrap_or(data_version)
            } else {
                return;
            };
            if latest != data_version {
                data_version = latest;
                let _ = app.emit("worker-updated", ());
            }
            reconcile(&engine, false);
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
}

pub fn headless(remove: bool) -> Result<(), String> {
    let profile = Profile::resolve().map_err(|_| DB)?;
    if remove {
        return scheduler::remove_installed(&profile);
    }
    if !profile.database().try_exists().map_err(|_| DB)? {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    if !profile.is_isolated() {
        #[link(name = "Security", kind = "framework")]
        extern "C" {
            fn SecKeychainSetUserInteractionAllowed(state: u8) -> i32;
        }
        // SAFETY: process-wide switch, before starting any worker threads.
        // The desktop is a separate process. No pointers cross this call.
        if unsafe { SecKeychainSetUserInteractionAllowed(0) } != 0 {
            return Err("Keychain unavailable.".into());
        }
    }
    let _gate = profile.worker_gate(false).map_err(|_| DB)?;
    let engine = Engine::worker(profile).map_err(|_| DB)?;
    worker::drain(&engine)
}
