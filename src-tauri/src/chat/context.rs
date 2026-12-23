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
        let chat = input
            .chat_id
            .as_deref()
            .map(|id| store::load(db, id))
            .transpose()
            .map_err(|_| STALE)?;
        let needs_review = input.review_draft
            || (input.replace.is_none() && chat.as_ref().is_some_and(|c| c.draft.review));
        let turns = chat.map(|c| c.turns).unwrap_or_default();
        let Some(head) = turns.last() else {
            // An independent child can have a parent, title and draft before
            // its first run. Its parent's history never enters this plan.
            if input.head.is_some() || input.replace.is_some() {
                return Err(STALE.into());
            }
            return Ok(Self {
                account,
                parent: None,
                review,
                confirm: needs_review,
            });
        };
        if Some(&head.run_id) != input.head.as_ref()
            || matches!(head.status.as_str(), "pending" | "streaming")
        {
            return Err(STALE.into());
        }
        let end = match &input.replace {
            Some(run) => turns
                .iter()
                .position(|t| &t.run_id == run && !t.inherited)
                .ok_or(STALE)?,
            None => turns.len(),
        };
        // Retry/edit reuses the original context, including its exclusions.
        // Continuation inherits that context plus the last visible pair.
        let previous = turns.get(end).unwrap_or(head);
        let prefix = &turns[..end];
        let mut ids = if previous.inherited {
            // No local run yet. Never consult a source run: its selected
            // variant may have changed, or the source may have been deleted.
            None
        } else {
            let mut ids = store::manifest(db, &previous.run_id).map_err(|_| DATABASE)?;
            if input.replace.is_none() {
                ids.push(format!("{}/user", head.run_id));
                if !head.text.is_empty() {
                    ids.push(format!("{}/assistant", head.run_id));
                }
            }
            Some(ids.into_iter().peekable())
        };
        for turn in prefix {
            for (role, body, excluded) in [
                ("user", &turn.prompt, turn.prompt_excluded),
                ("assistant", &turn.text, turn.reply_excluded),
            ] {
                let id = format!("{}/{role}", turn.run_id);
                // An older variant's manifest may predate a later exclusion.
                // Consume the matching ID but honor both sets of exclusions.
                let included = match &mut ids {
                    Some(ids) => ids.next_if_eq(&id).is_some(),
                    None => !body.is_empty(),
                };
                if included && !excluded {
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
        if ids.is_some_and(|mut ids| ids.next().is_some()) {
            return Err(STALE.into());
        }
        let confirm = needs_review
            || !previous.destination.matches(&account)
            || !head.destination.matches(&account);
        let parent = prefix
            .last()
            .filter(|t| !t.inherited)
            .map(|t| t.run_id.clone());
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
