//! Local conversation engine. Replay and execution have distinct
//! entry points. Only an explicit send can reach a provider.
pub(crate) mod artifacts;
mod context;
pub(crate) mod files;
mod history;
pub(crate) mod library;
pub(crate) mod scheduled;
mod store;
#[cfg(test)]
mod tests;
pub(crate) mod tools;
mod usage;

use crate::accounts::{Account, Provider};
use crate::engine::Engine;
use crate::providers::{self, Delta, Message};
use crate::util::new_id;
use context::Plan;
pub use context::Review;
pub use history::{ChatChange, SearchHit};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
pub(crate) use store::recover;
use tokio::sync::watch;
use usage::Usage;

const DATABASE: &str = "Could not save or load the conversation. Check disk space and reopen UAW.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendInput {
    artifact: Option<context::Selection>,
    tools: Option<tools::Options>,
    chat_id: Option<String>,
    fresh_from: Option<String>,
    fresh_replace: Option<String>,
    #[serde(default)]
    fresh: bool,
    #[serde(default)]
    preserve_draft: bool,
    head: Option<String>,
    replace: Option<String>,
    prompt: String,
    #[serde(default)]
    review_draft: bool,
    account_id: String,
    revision: i64,
    model: String,
    reasoning: Option<String>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Destination {
    account_id: String,
    account_name: String,
    revision: i64,
    provider: Provider,
    endpoint: String,
    model: String,
    reasoning: Option<String>,
}

impl Destination {
    fn matches(&self, account: &Account) -> bool {
        self.account_id == account.id
            && self.revision == account.revision
            && self.provider == account.provider
            && self.endpoint == account.endpoint
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    checkout_id: Option<String>,
    activity: Option<String>,
    project_id: Option<String>,
    temporary: bool,
    id: String,
    preview: String,
    parent_id: Option<String>,
    relation: String,
    fork_point: Option<String>,
    starred: bool,
    archived: bool,
    expanded: bool,
    selected: bool,
    status: Option<String>,
}

/// The selection identifies the public account revision, endpoint and model
/// in the UI. It is never used to authorize or route a provider request.
#[derive(Serialize, Deserialize)]
pub struct Draft {
    pub text: String,
    pub selection: String,
    pub review: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    id: String,
    draft: Draft,
    turns: Vec<Turn>,
    usage: Usage,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Turn {
    #[serde(skip)]
    artifact_reply: bool,
    activity: Option<String>,
    parent_run_id: Option<String>,
    parent_chat_id: Option<String>,
    budget: Option<tools::Budget>,
    calls: Vec<tools::Action>,
    sources: Vec<context::Reference>,
    run_id: String,
    prompt: String,
    text: String,
    status: String,
    error: Option<String>,
    #[serde(flatten)]
    destination: Destination,
    variants: Vec<String>,
    inherited: bool,
    prompt_only: bool,
    prompt_excluded: bool,
    reply_excluded: bool,
    usage: Usage,
}

#[derive(Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum Update {
    Started(Chat),
    Partial { run_id: String, text: String },
}

struct Request<'a> {
    account: &'a Account,
    key: Option<&'a str>,
    model: &'a str,
    reasoning: Option<&'a str>,
    messages: &'a [Message],
    tools: providers::Tools<'a>,
}

trait Transport: Sync {
    fn stream(
        &self,
        request: Request<'_>,
        emit: impl FnMut(Delta) -> Result<(), String> + Send,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send;
}

struct Http;
impl Transport for Http {
    async fn stream(
        &self,
        req: Request<'_>,
        emit: impl FnMut(Delta) -> Result<(), String> + Send,
    ) -> Result<(), String> {
        providers::stream_with_tools(
            req.account,
            req.key,
            req.model,
            req.reasoning,
            req.messages,
            req.tools,
            emit,
        )
        .await
    }
}

#[derive(Default)]
struct Progress {
    calls: Vec<providers::Call>,
    text: String,
    usage: providers::Usage,
    dirty: bool,
}

#[derive(Default)]
pub(crate) struct ActiveRuns(Mutex<HashMap<String, Signal>>);

struct Signal {
    parent: Option<String>,
    tx: watch::Sender<bool>,
}

impl ActiveRuns {
    pub(crate) fn idle(&self) -> bool {
        self.0.lock().is_ok_and(|data| data.is_empty())
    }

    fn enter<'a>(&'a self, id: &'a str, parent: Option<&str>) -> Result<ActiveRun<'a>, String> {
        let (tx, cancel) = watch::channel(false);
        let mut active = self.0.lock().map_err(|_| DATABASE)?;
        if active.contains_key(id) {
            return Err("This operation is already running.".into());
        }
        if parent.is_some_and(|p| active.get(p).is_none_or(|s| *s.tx.borrow())) {
            return Err("Parent stopped.".into());
        }
        active.insert(
            id.into(),
            Signal {
                parent: parent.map(str::to_owned),
                tx: tx.clone(),
            },
        );
        Ok(ActiveRun {
            runs: self,
            id,
            cancel,
            tx,
        })
    }

    fn stop(&self, id: Option<&str>) -> Result<(), String> {
        let active = self.0.lock().map_err(|_| DATABASE)?;
        for (run, signal) in active.iter() {
            let mut current = Some(run.as_str());
            while let Some(key) = current {
                if id.is_none() || id == Some(key) {
                    signal.tx.send_replace(true);
                    break;
                }
                current = active.get(key).and_then(|p| p.parent.as_deref());
            }
        }
        Ok(())
    }

    pub(crate) fn shutdown(&self) {
        let _ = self.stop(None);
        for _ in 0..60 {
            if self.0.lock().is_ok_and(|a| a.is_empty()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

// Keep ownership through the final transaction, even if Stop was requested.
// If execution is dropped early, the last checkpoint is recoverable on read.
struct ActiveRun<'a> {
    runs: &'a ActiveRuns,
    cancel: watch::Receiver<bool>,
    tx: watch::Sender<bool>,
    id: &'a str,
}
impl Drop for ActiveRun<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.runs.0.lock() {
            active.remove(self.id);
        }
    }
}

impl Engine {
    pub(crate) fn connection(&self) -> Result<MutexGuard<'_, Connection>, String> {
        self.db.lock().map_err(|_| DATABASE.into())
    }

    pub fn list_chats(&self) -> Result<Vec<Summary>, String> {
        store::list(&*self.connection()?).map_err(|_| DATABASE.into())
    }

    pub fn load_chat(&self, id: &str) -> Result<Chat, String> {
        let mut db = self.connection()?;
        let mut chat = store::load(&db, id).map_err(|_| DATABASE)?;
        if let Some(turn) = chat.turns.last_mut() {
            if matches!(turn.status.as_str(), "pending" | "streaming")
                && !scheduled::owned(&db, &turn.run_id)?
                && !self
                    .active
                    .0
                    .lock()
                    .map_err(|_| DATABASE)?
                    .contains_key(&turn.run_id)
            {
                store::seal(
                    &mut db,
                    &turn.run_id,
                    "interrupted",
                    None,
                    &turn.text,
                    &turn.usage,
                )
                .map_err(|_| DATABASE)?;
                turn.status = "interrupted".into();
            }
        }
        Ok(chat)
    }

    pub fn select_variant(&self, id: &str, run: &str) -> Result<Chat, String> {
        store::select(&*self.connection()?, id, run)
            .map_err(|_| "This variant is unavailable or still running.".into())
    }

    pub fn inspect_chat(&self, input: &SendInput) -> Result<Review, String> {
        Ok(Plan::inspect(&*self.connection()?, input)?.review)
    }

    pub fn prepare_chat(&self, input: &SendInput) -> Result<Option<Review>, String> {
        let plan = Plan::build(&*self.connection()?, input)?;
        Ok(plan.confirm.then_some(plan.review))
    }

    pub fn stop_chat(&self, run: &str) -> Result<(), String> {
        self.active.stop(Some(run))?;
        if !self.headless() {
            crate::automation::stop_chat(self, run)?;
        }
        Ok(())
    }

    pub async fn send_chat(
        &self,
        input: SendInput,
        review: Option<Review>,
        excluded: Vec<String>,
        update: impl FnMut(Update) + Send,
    ) -> Result<Chat, String> {
        self.execute(input, review, excluded, update, &Http).await
    }

    async fn execute(
        &self,
        input: SendInput,
        review: Option<Review>,
        excluded: Vec<String>,
        mut update: impl FnMut(Update) + Send,
        transport: &impl Transport,
    ) -> Result<Chat, String> {
        let run = new_id();
        let chat = input.chat_id.clone().unwrap_or_else(new_id);
        let owner = self.active.enter(&run, None)?;
        let (plan, snapshot) = {
            let mut db = self.connection()?;
            // Authorize the same snapshot that becomes the durable run. A
            // concurrent writer invalidating it cannot commit a stale choice.
            let tx = db.transaction().map_err(|_| DATABASE)?;
            let mut plan = Plan::build(&tx, &input)?;
            plan.authorize(review.as_ref(), &excluded)?;
            let snapshot = store::begin(
                tx,
                store::Pending {
                    chat: &chat,
                    run: &run,
                    input: &input,
                    plan: &plan,
                },
            )
            .map_err(|_| DATABASE)?;
            (plan, snapshot)
        };
        drop(review); // Release the renderer's copy of any images before streaming.
        update(Update::Started(snapshot));
        let artifact = plan.artifact();
        let mut messages: Vec<_> = plan
            .review
            .history
            .into_iter()
            .map(|part| part.message)
            .collect();
        messages.push(Message {
            role: "user".into(),
            content: input.prompt,
            image: None,
        });
        let share = plan.review.tools.as_ref().map(|t| t.share(&run));
        tools::Execution {
            engine: self,
            transport,
            run: run.clone(),
            chat,
            account: plan.account,
            destination: plan.review.destination,
            messages,
            artifact,
            catalog: plan.review.tools,
            share,
            cancel: owner.cancel.clone(),
            signal: owner.tx.clone(),
        }
        .drive(&mut update)
        .await
    }
}

// Poll the wire and the stop signal together, including while connecting
// or waiting for a stalled server. Never queue a task that can outlive stop.
async fn receive(
    request: Request<'_>,
    transport: &impl Transport,
    mut stopped: watch::Receiver<bool>,
    progress: &Mutex<Progress>,
    mut flush: impl FnMut(&Progress) -> Result<(), String>,
) -> Result<&'static str, String> {
    let response = transport.stream(request, |delta| {
        let mut p = progress.lock().map_err(|_| DATABASE)?;
        match delta {
            Delta::Text(text) => p.text.push_str(&text),
            Delta::Usage(usage) => p.usage = usage,
            Delta::Call(call) => p.calls.push(call),
        }
        p.dirty = true;
        Ok(())
    });
    tokio::pin!(response);
    let mut clock = tokio::time::interval(Duration::from_millis(75));
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            _ = stopped.wait_for(|v|*v) => return Ok("stopped"),
            result = &mut response => return result.map(|()| "completed"),
            _ = clock.tick() => {
                let mut p = progress.lock().map_err(|_| DATABASE)?;
                if p.dirty {
                    flush(&p)?;
                    p.dirty = false;
                }
            }
        }
    }
}
