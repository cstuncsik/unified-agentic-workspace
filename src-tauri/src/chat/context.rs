//! The same Rust projection drives review and the wire request. In particular
//! neither a webview nor an adapter can supply additional history.
use super::{store, Destination, Review, SendInput, DATABASE};
use crate::accounts::{self, Account};
use crate::providers::{self, Message};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

const STALE: &str = "This conversation changed. Reopen it before sending.";
const LIMIT: usize = 128 * 1024;
const TOO_LONG: &str = "This request exceeds 128 KiB of text. Shorten the message, exclude history or start a new chat.";

#[derive(Serialize, Deserialize, PartialEq)]
pub struct Part {
    pub id: String,
    #[serde(flatten)]
    pub message: Message,
}

pub struct Plan {
    pub account: Account,
    pub parent: Option<String>,
    pub review: Review,
    pub confirm: bool,
}

impl Plan {
    pub fn build(db: &Connection, input: &SendInput) -> Result<Self, String> {
        let account = accounts::get(db, &input.account_id)?;
        if account.revision != input.revision {
            return Err("Account changed. Check the destination in Settings.".into());
        }
        if !account.models.contains(&input.model) {
            return Err("Choose an available model or add the model ID in Settings.".into());
        }
        if input.reasoning.as_ref().is_some_and(|effort| {
            !providers::reasoning_options(account.provider, &input.model).contains(&effort.as_str())
        }) {
            return Err("This model does not support the selected reasoning effort.".into());
        }
        if input.prompt.trim().is_empty() {
            return Err("Enter a message.".into());
        }
        if input.prompt.len() > LIMIT {
            return Err(TOO_LONG.into());
        }
        let destination = Destination {
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            revision: account.revision,
            provider: account.provider,
            endpoint: account.endpoint.clone(),
            model: input.model.clone(),
            reasoning: input.reasoning.clone(),
        };
        let mut review = Review {
            destination,
            history: vec![],
            prompt: input.prompt.clone(),
        };
        let Some(id) = &input.chat_id else {
            if input.head.is_some() || input.replace.is_some() {
                return Err(STALE.into());
            }
            return Ok(Self {
                account,
                parent: None,
                review,
                confirm: false,
            });
        };
        let chat = store::load(db, id).map_err(|_| STALE)?;
        let head = chat.turns.last().ok_or(STALE)?;
        if Some(&head.run_id) != input.head.as_ref()
            || matches!(head.status.as_str(), "pending" | "streaming")
        {
            return Err(STALE.into());
        }
        let end = match &input.replace {
            Some(run) => chat
                .turns
                .iter()
                .position(|t| &t.run_id == run)
                .ok_or(STALE)?,
            None => chat.turns.len(),
        };
        // Retry/edit reuses the original context, including its exclusions.
        // Continuation inherits that context plus the last visible pair.
        let previous = chat.turns.get(end).unwrap_or(head);
        let mut ids = store::manifest(db, &previous.run_id).map_err(|_| DATABASE)?;
        if input.replace.is_none() {
            ids.push(format!("{}/user", head.run_id));
            if !head.text.is_empty() {
                ids.push(format!("{}/assistant", head.run_id));
            }
        }
        let prefix = &chat.turns[..end];
        let mut ids = ids.into_iter().peekable();
        for turn in prefix {
            for (role, body) in [("user", &turn.prompt), ("assistant", &turn.text)] {
                let id = format!("{}/{role}", turn.run_id);
                if ids.next_if_eq(&id).is_some() {
                    review.history.push(Part {
                        id,
                        message: Message {
                            role: role.into(),
                            content: body.clone(),
                        },
                    });
                }
            }
        }
        if ids.next().is_some() {
            return Err(STALE.into());
        }
        let confirm =
            !previous.destination.matches(&account) || !head.destination.matches(&account);
        let parent = prefix.last().map(|t| t.run_id.clone());
        let plan = Self {
            account,
            parent,
            review,
            confirm,
        };
        if !confirm {
            plan.bound()?;
        }
        Ok(plan)
    }

    fn bound(&self) -> Result<(), String> {
        let size = self
            .review
            .history
            .iter()
            .map(|p| p.message.content.len())
            .sum::<usize>();
        if size + self.review.prompt.len() > LIMIT {
            return Err(TOO_LONG.into());
        }
        Ok(())
    }

    pub fn authorize(
        &mut self,
        review: Option<&Review>,
        excluded: &[String],
    ) -> Result<(), String> {
        if self.confirm.then_some(&self.review) != review
            || (!self.confirm && !excluded.is_empty())
            || excluded
                .iter()
                .any(|id| !self.review.history.iter().any(|part| &part.id == id))
        {
            return Err("Review the current destination and history before sending.".into());
        }
        self.review
            .history
            .retain(|part| !excluded.contains(&part.id));
        self.bound()
    }
}
