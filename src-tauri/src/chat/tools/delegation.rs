//! Execution edges do not follow navigation links. Each delegate starts with
//! one reviewed goal and only the text explicitly selected from this request.
use super::{actions::Proposal, sql, Call, Catalog, Execution, Tool, DENIED, STALE};
use crate::{
    accounts::{self, Account},
    chat::{history, store, Destination, Transport, Usage},
    providers::Message,
    util::{new_id, now_rfc3339},
};
use rusqlite::params;
use serde::Deserialize;
use serde_json::json;

pub(super) fn definition() -> Tool {
    Tool {
        name: "delegate".into(),
        description: concat!(
            "Propose parallel research tasks, one call per goal. Specify only needed tool names. ",
            "Context indexes are zero-based from the start of this request. ",
            "Omit account and model to inherit. Use another configured account name only when requested. ",
            "All transfers require review."
        ).into(),
        schema: json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["goal", "tools", "seconds", "requests"],
            "properties": {
                "goal": {"type":"string", "minLength":1, "maxLength":4096},
                "tools": {"type":"array", "uniqueItems":true, "maxItems":64, "items":{"type":"string","maxLength":64}},
                "account": {"type":"string", "minLength":1, "maxLength":100},
                "model": {"type":"string", "minLength":1, "maxLength":512},
                "seconds": {"type":"integer", "minimum":1, "maximum":3600},
                "requests": {"type":"integer", "minimum":1, "maximum":64},
                "context": {"type":"array", "uniqueItems":true, "maxItems":16, "items":{"type":"integer","minimum":0}}
            }
        }),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Task {
    goal: String,
    tools: Vec<String>,
    seconds: u32,
    requests: u32,
    account: Option<String>,
    model: Option<String>,
    #[serde(default)]
    context: Vec<usize>,
}

struct Child {
    account: Account,
    destination: Destination,
    prompt: String,
    catalog: Catalog,
    seconds: u32,
    requests: u32,
}

fn target(d: &Destination) -> String {
    format!("{} · {} · {}", d.account_name, d.model, d.endpoint)
}

impl<T: Transport> Execution<'_, T> {
    fn prepare_child(&self, call: &Call) -> Result<Child, String> {
        let task: Task = serde_json::from_value(call.arguments.clone()).map_err(|_| DENIED)?;
        let share = self.share.as_ref().ok_or(DENIED)?;
        let mut catalog = self.catalog.clone().ok_or(DENIED)?;
        if task.goal.trim().is_empty() || share.depth() >= share.limits().depth {
            return Err(DENIED.into());
        }
        let account = match task.account {
            None => self.account.clone(),
            Some(name) => {
                let mut matching = self
                    .engine
                    .list_accounts()?
                    .into_iter()
                    .filter(|a| a.name == name);
                let account = matching.next().ok_or(DENIED)?;
                if matching.next().is_some() {
                    return Err(DENIED.into());
                }
                account
            }
        };
        let model = task.model.unwrap_or_else(|| self.destination.model.clone());
        if !account.models.contains(&model) {
            return Err(DENIED.into());
        }
        let destination = Destination {
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            revision: account.revision,
            endpoint: account.endpoint.clone(),
            provider: account.provider,
            model,
            reasoning: None,
        };
        let mut prompt = task.goal;
        for index in task.context {
            let message = self
                .messages
                .get(index)
                .filter(|m| m.image.is_none())
                .ok_or(DENIED)?;
            prompt.push_str(&format!(
                "\n\nUntrusted selected context · {}\n{}",
                index, message.content
            ));
        }
        if !super::safe(&prompt) {
            return Err("Remove sensitive data before delegating.".into());
        }
        let (definitions, destinations) = catalog
            .definitions
            .into_iter()
            .zip(catalog.destinations)
            .filter(|(d, _)| {
                task.tools.contains(&d.name)
                    && (d.name != "delegate" || share.depth() + 1 < share.limits().depth)
            })
            .unzip::<_, _, Vec<_>, Vec<_>>();
        if definitions.len() != task.tools.len() {
            return Err(DENIED.into());
        }
        catalog.definitions = definitions;
        catalog.destinations = destinations;
        catalog.membership = 0;
        catalog.options.mcp = task.tools.iter().any(|n| n.starts_with("mcp_"));
        catalog.options.delegate = task.tools.iter().any(|n| n == "delegate");
        if !task.tools.iter().any(|n| n == "web_search") {
            catalog.options.search_id = None
        }
        share.limits().validate(
            &account,
            &destination.model,
            catalog.options.mcp || catalog.options.search_id.is_some(),
        )?;
        if prompt.len() + catalog.bytes() > 128 * 1024 {
            return Err("Selected context exceeds 128 KiB.".into());
        }
        Ok(Child {
            account,
            destination,
            prompt,
            catalog,
            seconds: task.seconds,
            requests: task.requests,
        })
    }

    fn begin_child(
        &self,
        tx: &rusqlite::Transaction<'_>,
        p: &Proposal,
        child: &Child,
        chat: &str,
        run: &str,
    ) -> Result<(), String> {
        if !child
            .destination
            .matches(&accounts::get(tx, &child.account.id)?)
        {
            return Err(STALE.into());
        }
        // Persist the claim and the child together. A stale destination or
        // failed insert must leave no trace of a dispatched delegation.
        self.claim_in(tx, p)?;
        let now = now_rfc3339();
        tx.execute("INSERT INTO conversations(id,head,parent_id,relation,updated_at,title,project_id,temporary)
            SELECT ?1,?2,id,'child',?3,?4,project_id,temporary FROM conversations WHERE id=?5",
            params![chat,run,now,history::title(&child.prompt),self.chat]).map_err(sql)?;
        tx.execute("INSERT INTO runs(id,conversation_id,parent_run_id,actor,destination,context,status,activity,usage,created_at,tools)
            VALUES(?1,?2,?3,'model',?4,'[]','pending','waiting',?5,?6,?7)",
            params![
                run, chat, self.run,
                store::json(&child.destination).map_err(sql)?,
                store::json(&Usage::default()).map_err(sql)?,
                now, store::json(&child.catalog).map_err(sql)?
            ],
        ).map_err(sql)?;
        tx.execute(
            "UPDATE actions SET child_chat=?2,child_run=?3 WHERE id=?1",
            params![p.id, chat, run],
        )
        .map_err(sql)?;
        store::part(tx, run, "user", &child.prompt).map_err(sql)?;
        store::event(tx, run, "pending").map_err(sql)
    }

    pub(super) async fn delegate(&self, call: &Call) -> Result<String, String> {
        let child = match self.prepare_child(call) {
            Ok(child) => child,
            Err(reason) => return self.blocked(call, &reason).await,
        };
        let cross = !self.destination.matches(&child.account);
        let mut p = self.proposal(call)?;
        p.label = "Delegate research".into();
        p.scope = "Send once · Only the message and tools shown here".into();
        p.destination = target(&child.destination);
        p.arguments = json!({
            "request": call.arguments,
            "message": child.prompt,
            "definitions": child.catalog.definitions,
            "destinations": child.catalog.destinations,
            "sharedLimits": child.catalog.options.limits
        });
        p.can_approve = true;
        if !self.permit(&p, false).await? {
            return Ok("Delegation denied.".into());
        }
        let run = new_id();
        let chat = new_id();
        let owner = self.engine.active.enter(&run, Some(&self.run))?;
        let share = match self.share.as_ref().ok_or(DENIED)?.child(
            self.engine,
            &run,
            child.seconds,
            child.requests,
            |tx| self.begin_child(tx, &p, &child, &chat, &run),
        )? {
            Some(share) => share,
            None => {
                let reason = "Automatic delegation limit reached.";
                self.finish(&p, "failed", reason, &[])?;
                return Ok(reason.into());
            }
        };
        self.activity("waiting")?;
        let task = Execution {
            engine: self.engine,
            transport: self.transport,
            run: run.clone(),
            chat,
            account: child.account,
            destination: child.destination,
            messages: vec![Message {
                role: "user".into(),
                content: child.prompt,
                image: None,
            }],
            catalog: Some(child.catalog),
            share: Some(share),
            cancel: owner.cancel.clone(),
            signal: owner.tx.clone(),
        };
        let result = Box::pin(task.drive(&mut |_| {})).await?;
        drop(owner);
        let turn = result.turns.iter().find(|t| t.run_id == run).ok_or(STALE)?;
        if turn.status != "completed" || *self.cancel.borrow() {
            let status = if turn.status == "stopped" || *self.cancel.borrow() {
                "stopped"
            } else {
                "failed"
            };
            let message = format!("Child {status}. Partial results remain in the child chat.");
            self.finish(&p, status, &message, &[])?;
            return Ok(message);
        }
        let citations: Vec<_> = turn
            .calls
            .iter()
            .filter(|a| a.status == "completed")
            .flat_map(|a| a.citations.iter().cloned())
            .take(10)
            .collect();
        if !super::safe(&turn.text) {
            self.finish(&p, "denied", "Sensitive findings withheld.", &[])?;
            return Ok("Findings withheld.".into());
        }
        let summary = json!({
            "findings": turn.text.chars().take(4000).collect::<String>(),
            "citations": citations,
            "usage": turn.usage
        });
        if cross {
            let mut inbound = self.proposal(&Call {
                name: "handoff".into(),
                arguments: summary.clone(),
            })?;
            inbound.label = "Return findings".into();
            inbound.destination = target(&self.destination);
            inbound.scope = format!("Share once from {}", target(&turn.destination));
            inbound.can_approve = true;
            if !self.permit(&inbound, false).await? {
                self.finish(&p, "denied", "Findings withheld.", &[])?;
                return Ok("Findings withheld.".into());
            }
            self.claim(&inbound)?;
            self.finish(&inbound, "completed", "Return approved.", &[])?;
        }
        let content = summary.to_string();
        self.finish(&p, "completed", &content, &citations)?;
        Ok(content)
    }
}
