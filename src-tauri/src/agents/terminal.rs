//! A terminal is explicitly user-driven, never a tool call. Input and output
//! stay in memory. Its checkout lease outlives the panel and all I/O handles.
use super::process::Group;
use super::{current, environment, inspect, Inspection, Plan, Report, STALE, UNCHECKED};
use crate::{checkouts, engine::Engine};
use serde::Serialize;
use std::{
    collections::HashMap,
    io::Write,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, SyncSender},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use tauri::{ipc::Channel, AppHandle, Manager, State};

#[cfg(not(test))]
#[path = "../services/agent/pty.rs"]
mod pty;
#[cfg(test)]
use crate::services::agent::pty;

const CLOSED: &str = "The terminal is unavailable.";
const UNCERTAIN: &str = "Terminal cleanup unconfirmed. Check running processes and recover the writer in the checkout panel.";

#[derive(Default)]
pub(crate) struct Registry(Mutex<Data>);
#[derive(Default)]
struct Data {
    local: Option<Plan>,
    checked: HashMap<String, Inspection>,
    active: HashMap<String, Session>,
}
struct Session {
    stop: Arc<AtomicBool>,
    input: Option<SyncSender<Input>>,
}
enum Input {
    Text(String),
    Size(u16, u16),
}

impl Registry {
    pub(crate) fn idle(&self) -> bool {
        self.0.lock().is_ok_and(|data| data.active.is_empty())
    }

    pub(super) fn local(&self) -> Result<Plan, String> {
        self.0
            .lock()
            .map_err(|_| STALE)?
            .local
            .clone()
            .ok_or_else(|| UNCHECKED.into())
    }
    pub(super) fn remember(
        &self,
        chat: &str,
        inspection: &Inspection,
        report: &Report,
    ) -> Result<(), String> {
        let mut data = self.0.lock().map_err(|_| STALE)?;
        if inspection.plan.id == "custom" {
            data.local = report.restricted.then(|| report.inspected.plan.clone());
        }
        data.checked.insert(chat.into(), inspection.clone());
        Ok(())
    }
    pub(crate) fn invalidate(&self) {
        if let Ok(mut data) = self.0.lock() {
            data.checked.clear();
            data.local = None;
        }
    }
    pub(crate) fn shutdown(&self) {
        if let Ok(data) = self.0.lock() {
            for session in data.active.values() {
                session.stop.store(true, Ordering::Release);
            }
        }
        // Keep the app alive while the PTY owner escalates and reaps. On
        // timeout the durable lease marker survives for manual recovery.
        for _ in 0..32 {
            if self.0.lock().is_ok_and(|data| data.active.is_empty()) {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
    fn send(&self, chat: &str, input: Input) -> Result<(), String> {
        let data = self.0.lock().map_err(|_| CLOSED)?;
        let queue = data
            .active
            .get(chat)
            .and_then(|s| s.input.as_ref())
            .ok_or(CLOSED)?;
        queue
            .try_send(input)
            .map_err(|_| "Terminal busy. Try again.".into())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Event {
    Waiting,
    Running,
    Output(Vec<u8>),
}

#[tauri::command]
pub(crate) async fn start_terminal(
    app: AppHandle,
    chat: String,
    inspection: Inspection,
    consent: bool,
    channel: Channel<Event>,
) -> Result<(), String> {
    if !consent {
        return Err("Review terminal permissions first.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let engine = app.state::<Engine>();
        let stop = Arc::new(AtomicBool::default());
        {
            let mut data = engine.agents.0.lock().map_err(|_| CLOSED)?;
            if data.checked.remove(&chat).as_ref() != Some(&inspection) {
                return Err(STALE.into());
            }
            if data.active.contains_key(&chat) {
                return Err("A terminal is already open in this chat.".into());
            }
            data.active.insert(
                chat.clone(),
                Session {
                    stop: stop.clone(),
                    input: None,
                },
            );
        }
        let result = run(&engine, &chat, &inspection, stop, channel);
        if let Ok(mut data) = engine.agents.0.lock() {
            data.active.remove(&chat);
        }
        result
    })
    .await
    .map_err(|_| UNCERTAIN)?
}

fn run(
    engine: &Engine,
    chat: &str,
    expected: &Inspection,
    stop: Arc<AtomicBool>,
    channel: Channel<Event>,
) -> Result<(), String> {
    let (c, policy) = current(engine, chat)?;
    if c.id != expected.checkout || policy != expected.policy {
        return Err(STALE.into());
    }
    let lease = checkouts::acquire(
        engine.profile(),
        &c,
        || stop.load(Ordering::Acquire),
        || {
            let _ = channel.send(Event::Waiting);
        },
    )?;
    if &inspect(engine, chat, &expected.plan.id)? != expected || stop.load(Ordering::Acquire) {
        return Err(STALE.into());
    }
    let p = &expected.plan;
    let args: Vec<_> = p.args.iter().map(String::as_str).collect();
    let env: Vec<_> = environment(true).into_iter().collect();
    let (tx, rx) = sync_channel(256);
    engine
        .agents
        .0
        .lock()
        .map_err(|_| CLOSED)?
        .active
        .get_mut(chat)
        .ok_or(CLOSED)?
        .input = Some(tx);
    if current(engine, chat)? != (c.clone(), policy) || stop.load(Ordering::Acquire) {
        return Err(STALE.into());
    }
    let pty::Spawned {
        mut child,
        mut handle,
        reader,
    } = pty::spawn(
        &p.program,
        &args,
        std::path::Path::new(&c.path),
        &env,
        80,
        24,
    )
    .map_err(|_| "Could not start the terminal. Check the executable and permissions.")?;
    let Ok(mut group) = Group::terminal(child.as_ref()) else {
        let _ = handle.killer.kill();
        let _ = child.wait();
        lease.quarantine();
        return Err(UNCERTAIN.into());
    };
    if channel.send(Event::Running).is_err() {
        stop.store(true, Ordering::Release);
    }
    let closed = stop.clone();
    thread::spawn(move || {
        pty::pump(reader, |bytes| {
            if channel.send(Event::Output(bytes.to_vec())).is_err() {
                closed.store(true, Ordering::Release);
            }
        });
    });
    // A full PTY pipe must not block cancellation or the registry lock.
    thread::spawn(move || {
        while let Ok(input) = rx.recv() {
            match input {
                Input::Text(text) => {
                    if handle.writer.write_all(text.as_bytes()).is_err() {
                        break;
                    }
                }
                Input::Size(cols, rows) => {
                    let _ = handle.master.resize(portable_pty::PtySize {
                        cols,
                        rows,
                        pixel_width: 0,
                        pixel_height: 0,
                    });
                }
            }
        }
    });
    let mut ticks = 0;
    loop {
        #[cfg(unix)]
        group.track();
        if stop.load(Ordering::Acquire) || !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        // Revocation, detachment or deletion never gives a live terminal a
        // different checkout, and cannot leave it running without a Stop UI.
        if ticks % 10 == 0 && !current(engine, chat).is_ok_and(|(live, _)| live.id == c.id) {
            break;
        }
        ticks += 1;
        thread::sleep(Duration::from_millis(50));
    }
    group.terminate();
    for i in 0..24 {
        if matches!(child.try_wait(), Ok(Some(_))) && !group.active() {
            group.release();
            return Ok(());
        }
        if i == 4 {
            group.kill();
        }
        thread::sleep(Duration::from_millis(50));
    }
    lease.quarantine();
    Err(UNCERTAIN.into())
}

#[tauri::command]
pub(crate) fn terminal_input(
    engine: State<'_, Engine>,
    chat: String,
    text: String,
) -> Result<(), String> {
    if text.len() > 65536 {
        return Err("Paste at most 64 KiB at a time.".into());
    }
    engine.agents.send(&chat, Input::Text(text))
}
#[tauri::command]
pub(crate) fn resize_terminal(
    engine: State<'_, Engine>,
    chat: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    engine
        .agents
        .send(&chat, Input::Size(cols.clamp(2, 500), rows.clamp(2, 500)))
}
#[tauri::command]
pub(crate) fn stop_terminal(engine: State<'_, Engine>, chat: String) -> Result<(), String> {
    let data = engine.agents.0.lock().map_err(|_| CLOSED)?;
    data.active
        .get(&chat)
        .ok_or(CLOSED)?
        .stop
        .store(true, Ordering::Release);
    Ok(())
}
