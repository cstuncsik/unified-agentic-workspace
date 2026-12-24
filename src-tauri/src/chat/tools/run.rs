use super::{sql, Catalog, Share, STALE};
use crate::chat::scheduled;
use crate::chat::{
    context::Attachment, receive, store, Chat, Destination, Engine, Progress, Request, Transport,
    Update, Usage, DATABASE,
};
use crate::{
    accounts::{self, Account},
    providers::{Call, Message, Round, Tools},
};
use futures_util::future::join_all;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tokio::sync::watch;

pub(crate) struct Execution<'a, T> {
    pub engine: &'a Engine,
    pub transport: &'a T,
    pub run: String,
    pub chat: String,
    pub account: Account,
    pub destination: Destination,
    pub messages: Vec<Message>,
    pub artifact: Option<Attachment>,
    pub catalog: Option<Catalog>,
    pub share: Option<Share>,
    pub cancel: watch::Receiver<bool>,
    pub signal: watch::Sender<bool>,
}

// Only public, validated wire data. Never retain the credential, hidden
// reasoning or opaque provider state. Completed pairs are never invoked again.
#[derive(Serialize, Deserialize)]
struct Continuation {
    rounds: Vec<Round>,
    current: Round,
    pending: Vec<Call>,
}

#[derive(Default)]
struct Output {
    text: String,
    usage: Option<Usage>,
}

impl Output {
    // A continuation is a new response. Separate adjacent paragraphs and
    // never concatenate a credential suffix with the start of another stream.
    fn append(&self, next: &str, key: Option<&str>) -> Result<String, String> {
        let separator = if self.text.is_empty() || next.is_empty() {
            ""
        } else {
            "\n\n"
        };
        if self.text.len() + separator.len() + next.len() > 4 * 1024 * 1024 {
            return Err("The reply exceeded the 4 MiB limit.".into());
        }
        let text = format!("{}{separator}{next}", self.text);
        if key.is_some_and(|s| !s.is_empty() && text.contains(s)) {
            return Err(
                "The provider echoed a credential. Check the endpoint and rotate the key.".into(),
            );
        }
        Ok(text)
    }
}

impl<T: Transport> Execution<'_, T> {
    pub(super) fn check(&self) -> Result<(), String> {
        self.check_request(false)
    }

    fn check_request(&self, first: bool) -> Result<(), String> {
        if *self.cancel.borrow() || self.share.as_ref().is_some_and(|s| !s.live()) {
            return Err("Stopped.".into());
        }
        let db = self.engine.connection()?;
        if self.engine.headless() {
            scheduled::check(&db, &self.run)?;
        }
        if let Some(tools) = &self.catalog {
            tools.check(&db, &self.chat)?;
        }
        let account = accounts::get(&db, &self.account.id)?;
        if !self.destination.matches(&account) || !account.models.contains(&self.destination.model)
        {
            return Err(STALE.into());
        }
        if first {
            // The selected version may have changed during an update
            // callback, credential lookup or wait for execution capacity.
            // After dispatch the run stays pinned to its approved input.
            if let Some(attachment) = &self.artifact {
                attachment.recheck(&db, &self.chat)?;
            }
        }
        Ok(())
    }

    pub(super) fn activity(&self, state: &str) -> Result<(), String> {
        self.engine
            .connection()?
            .execute(
                "UPDATE runs SET activity=CASE WHEN EXISTS(
            SELECT 1 FROM actions WHERE run_id=?1 AND status='approval' AND decision IS NULL)
            THEN 'approval' ELSE ?2 END WHERE id=?1",
                params![self.run, state],
            )
            .map_err(sql)?;
        Ok(())
    }

    pub(in crate::chat) async fn drive(
        &self,
        update: &mut (dyn FnMut(Update) + Send),
    ) -> Result<Chat, String> {
        let mut output = Output::default();
        let timer = self.share.as_ref().map(|s| s.timer(self.signal.clone()));
        let result = self.generate(update, &mut output).await;
        if let Some(task) = timer {
            task.abort()
        }
        if self.engine.headless()
            && result.as_ref().err().map(String::as_str) == Some(scheduled::PAUSED)
        {
            return Err(scheduled::PAUSED.into());
        }
        let (status, error) = if self.share.as_ref().is_some_and(|s| !s.live()) {
            ("failed", Some("The time limit was reached.".into()))
        } else if *self.cancel.borrow() {
            ("stopped", None)
        } else if let Err(error) = result {
            ("failed", Some(error))
        } else {
            ("completed", None)
        };
        store::seal(
            &mut *self.engine.connection()?,
            &self.run,
            status,
            error.as_deref(),
            &output.text,
            &output.usage.unwrap_or_default(),
        )
        .map_err(sql)?;
        self.engine.load_chat(&self.chat)
    }

    // Scheduled batches have one durable approval cursor. A worker may exit
    // at any cursor. A crash elsewhere is uncertain and never auto-resumed.
    async fn complete_batch(&self, mut state: Continuation) -> Result<Vec<Round>, String> {
        while let Some(call) = state.pending.first().cloned() {
            let pair = match self.invoke(call).await {
                Err(e) if e == scheduled::PAUSED => {
                    if self.engine.connection()?.execute("UPDATE occurrences SET continuation=?2 WHERE id=?1 AND status='running'",
                      params![self.run,store::json(&state).map_err(sql)?]).map_err(sql)?!=1{return Err(STALE.into())}
                    return Err(e);
                }
                other => other?,
            };
            state.pending.remove(0);
            state.current.pairs.push(pair);
        }
        state.rounds.push(state.current);
        Ok(state.rounds)
    }

    fn continuation(&self, output: &mut Output) -> Result<Option<Continuation>, String> {
        let db = self.engine.connection()?;
        let (raw,text,usage):(Option<String>,String,String)=db.query_row("SELECT o.continuation,r.checkpoint,r.usage FROM runs r JOIN occurrences o ON r.occurrence=o.id WHERE r.id=?1",
            [&self.run],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(sql)?;
        if let Some(raw) = raw {
            output.text = text;
            output.usage = Some(crate::automation::decode(&usage)?);
            return Ok(Some(crate::automation::decode(&raw)?));
        }
        Ok(None)
    }

    async fn generate(
        &self,
        update: &mut (dyn FnMut(Update) + Send),
        output: &mut Output,
    ) -> Result<(), String> {
        if let Some(share) = &self.share {
            share.attach(self.engine, &self.run)?
        }
        let mut rounds = vec![];
        let scheduled =
            self.engine.headless() && self.share.as_ref().is_some_and(|s| s.depth() == 0);
        if scheduled {
            if let Some(state) = self.continuation(output)? {
                rounds = self.complete_batch(state).await?;
            }
        }
        loop {
            let tools = Tools {
                definitions: self
                    .catalog
                    .as_ref()
                    .map_or(&[], |c| c.definitions.as_slice()),
                rounds: &rounds,
            };
            let framing = self.catalog.as_ref().map_or(0, Catalog::bytes)
                + if rounds.is_empty() {
                    0
                } else {
                    serde_json::to_vec(&rounds).map_err(|_| DATABASE)?.len()
                };
            if framing + self.messages.iter().map(|m| m.content.len()).sum::<usize>() > 128 * 1024 {
                return Err("Tool history exceeds the 128 KiB request limit.".into());
            }
            let slot = if let Some(share) = &self.share {
                self.activity("waiting")?;
                Some(share.slot(self.cancel.clone()).await?)
            } else {
                None
            };
            let key = self.engine.credential(&self.account)?;
            if let Some(share) = &self.share {
                self.check()?;
                share.reserve(self.engine, &self.account, &self.destination.model)?;
                self.activity("running")?;
            }
            self.check_request(rounds.is_empty())?;
            let request = Request {
                account: &self.account,
                key: key.as_deref(),
                model: &self.destination.model,
                reasoning: self.destination.reasoning.as_deref(),
                messages: &self.messages,
                tools,
            };
            let input_chars = if self.messages.iter().any(|m| m.image.is_some()) {
                0
            } else {
                framing
                    + self
                        .messages
                        .iter()
                        .map(|m| m.content.chars().count())
                        .sum::<usize>()
            };
            let measure = |p: &Progress| {
                let mut visible = std::borrow::Cow::Borrowed(p.text.as_str());
                if !p.calls.is_empty() {
                    visible
                        .to_mut()
                        .push_str(&serde_json::to_string(&p.calls).unwrap_or_default());
                }
                let current = Usage::measure(
                    self.account.provider,
                    &self.destination.model,
                    p.usage,
                    input_chars,
                    &visible,
                );
                match output.usage.clone() {
                    Some(prev) => prev.combine(current),
                    None => current,
                }
            };
            let progress = Mutex::new(Progress::default());
            let result = receive(
                request,
                self.transport,
                self.cancel.clone(),
                &progress,
                |p| {
                    let text = output.append(&p.text, key.as_deref())?;
                    store::checkpoint(
                        &mut *self.engine.connection()?,
                        &self.run,
                        &text,
                        &measure(p),
                    )
                    .map_err(sql)?;
                    update(Update::Partial {
                        run_id: self.run.clone(),
                        text,
                    });
                    Ok(())
                },
            )
            .await;
            drop(slot);
            let p = progress.into_inner().map_err(|_| DATABASE)?;
            if !p.text.is_empty()
                || p.usage != crate::providers::Usage::default()
                || result == Ok("completed")
            {
                output.usage = Some(measure(&p));
            }
            output.text = output.append(&p.text, key.as_deref())?;
            if result? == "stopped" {
                return Ok(());
            }
            if self.catalog.is_some() {
                self.check()?;
            }
            if p.calls.is_empty() {
                return Ok(());
            }
            if self.catalog.is_none() {
                return Err(
                    "The model proposed a tool without permission. No action was taken.".into(),
                );
            }
            self.activity("waiting")?;
            store::checkpoint(
                &mut *self.engine.connection()?,
                &self.run,
                &output.text,
                &output.usage.clone().unwrap_or_default(),
            )
            .map_err(sql)?;
            // Never short circuit a sibling's cleanup or hold a slot while
            // awaiting a decision/child. Preserve wire order for continuation.
            if p.calls
                .iter()
                .enumerate()
                .any(|(i, c)| p.calls[..i].contains(c))
            {
                return Err("Duplicate tool request. No action was taken.".into());
            }
            if scheduled {
                if p.calls.iter().any(|c| {
                    c.arguments.to_string().len() > 16384
                        || !super::safe_args(&c.arguments)
                        || !super::safe(&c.name)
                        || key
                            .as_deref()
                            .is_some_and(|k| crate::strict_json::echoes(&c.arguments, k))
                }) {
                    return Err("Tool batch withheld. Remove sensitive arguments.".into());
                }
                let catalog = self.catalog.as_ref().ok_or(super::DENIED)?;
                self.engine.check_call_secrets(
                    catalog.project.as_deref(),
                    catalog.options.search_id.as_deref(),
                    &p.calls,
                )?;
                rounds = self
                    .complete_batch(Continuation {
                        rounds,
                        current: Round {
                            text: p.text,
                            pairs: vec![],
                        },
                        pending: p.calls,
                    })
                    .await?;
                continue;
            }
            let results = join_all(p.calls.into_iter().map(|call| self.invoke(call))).await;
            let pairs = results.into_iter().collect::<Result<Vec<_>, String>>()?;
            rounds.push(Round {
                text: p.text,
                pairs,
            });
        }
    }
}
