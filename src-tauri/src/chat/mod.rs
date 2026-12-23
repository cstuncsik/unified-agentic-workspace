//! Local conversation engine. Replay and execution have distinct
//! entry points. Only an explicit send can reach a provider.
mod context;
pub(crate) mod files;
mod history;
pub(crate) mod library;
mod store;
#[cfg(test)]
mod tests;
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
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
pub(crate) use store::recover;
use tokio::sync::Notify;
use usage::Usage;

const DATABASE: &str = "Could not save or load the conversation. Check disk space and reopen UAW.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendInput {
    chat_id: Option<String>,
    fresh_from: Option<String>,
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
}

trait Transport {
    async fn stream(
        &self,
        request: Request<'_>,
        emit: impl FnMut(Delta) -> Result<(), String> + Send,
    ) -> Result<(), String>;
}

struct Http;
impl Transport for Http {
    async fn stream(
        &self,
        req: Request<'_>,
        emit: impl FnMut(Delta) -> Result<(), String> + Send,
    ) -> Result<(), String> {
        providers::stream(
            req.account,
            req.key,
            req.model,
            req.reasoning,
            req.messages,
            emit,
        )
        .await
    }
}

#[derive(Default)]
struct Progress {
    text: String,
    usage: providers::Usage,
    dirty: bool,
}

#[derive(Default)]
pub(crate) struct ActiveRuns(Mutex<HashMap<String, Arc<Notify>>>);

// Keep ownership through the final transaction, even if Stop was requested.
// If execution is dropped early, the last checkpoint is recoverable on read.
struct ActiveRun<'a> {
    runs: &'a ActiveRuns,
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
    fn connection(&self) -> Result<MutexGuard<'_, Connection>, String> {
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
        if let Some(cancel) = self.active.0.lock().map_err(|_| DATABASE)?.get(run) {
            cancel.notify_one();
        }
        Ok(())
    }

    pub async fn send_chat(
        &self,
        input: SendInput,
        review: Option<Review>,
        excluded: Vec<String>,
        update: impl FnMut(Update),
    ) -> Result<Chat, String> {
        self.execute(input, review, excluded, update, &Http).await
    }

    async fn execute(
        &self,
        input: SendInput,
        review: Option<Review>,
        excluded: Vec<String>,
        mut update: impl FnMut(Update),
        transport: &impl Transport,
    ) -> Result<Chat, String> {
        let run = new_id();
        let chat = input.chat_id.clone().unwrap_or_else(new_id);
        let stopped = Arc::new(Notify::new());
        self.active
            .0
            .lock()
            .map_err(|_| DATABASE)?
            .insert(run.clone(), stopped.clone());
        let _owner = ActiveRun {
            runs: &self.active,
            id: &run,
        };
        let (plan, snapshot) = {
            let mut db = self.connection()?;
            let mut plan = Plan::build(&db, &input)?;
            plan.authorize(review.as_ref(), &excluded)?;
            let snapshot = store::begin(
                &mut db,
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
        let key = self.credential(&plan.account);
        let progress = Mutex::new(Progress::default());
        let mut usage = Usage::default();
        let result = match key {
            Ok(key) => {
                let request = Request {
                    account: &plan.account,
                    key: key.as_deref(),
                    model: &input.model,
                    reasoning: input.reasoning.as_deref(),
                    messages: &messages,
                };
                // A text approximation would undercount images. Prefer
                // unavailable input and cost until the provider reports usage.
                let input_chars = if messages.iter().any(|m| m.image.is_some()) {
                    0
                } else {
                    messages.iter().map(|m| m.content.chars().count()).sum()
                };
                let measure = |p: &Progress| {
                    Usage::measure(
                        plan.account.provider,
                        &input.model,
                        p.usage,
                        input_chars,
                        &p.text,
                    )
                };
                let result = receive(request, transport, &stopped, &progress, |p| {
                    self.checkpoint(&run, p, &measure(p))?;
                    update(Update::Partial {
                        run_id: run.clone(),
                        text: p.text.clone(),
                    });
                    Ok(())
                })
                .await;
                let progress = progress.lock().map_err(|_| DATABASE)?;
                if !progress.text.is_empty()
                    || progress.usage != providers::Usage::default()
                    || result == Ok("completed")
                {
                    usage = measure(&progress);
                }
                result
            }
            Err(error) => Err(error),
        };
        let progress = progress.into_inner().map_err(|_| DATABASE)?;
        let (status, error) = match result {
            Ok(status) => (status, None),
            Err(error) => ("failed", Some(error)),
        };
        store::seal(
            &mut *self.connection()?,
            &run,
            status,
            error.as_deref(),
            &progress.text,
            &usage,
        )
        .map_err(|_| DATABASE)?;
        self.load_chat(&chat)
    }

    fn checkpoint(&self, run: &str, p: &Progress, usage: &Usage) -> Result<(), String> {
        store::checkpoint(&mut *self.connection()?, run, &p.text, usage)
            .map_err(|_| DATABASE.into())
    }
}

// Poll the wire and the stop signal together, including while connecting
// or waiting for a stalled server. Never queue a task that can outlive stop.
async fn receive(
    request: Request<'_>,
    transport: &impl Transport,
    stopped: &Notify,
    progress: &Mutex<Progress>,
    mut flush: impl FnMut(&Progress) -> Result<(), String>,
) -> Result<&'static str, String> {
    let response = transport.stream(request, |delta| {
        let mut p = progress.lock().map_err(|_| DATABASE)?;
        match delta {
            Delta::Text(text) => p.text.push_str(&text),
            Delta::Usage(usage) => p.usage = usage,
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
            _ = stopped.notified() => return Ok("stopped"),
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
