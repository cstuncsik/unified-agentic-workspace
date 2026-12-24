//! Execution edges do not follow navigation links. Each delegate starts with
//! one reviewed goal and only the text explicitly selected from this request.
use super::{actions::Proposal, native, sql, Call, Catalog, Execution, Tool, DENIED, STALE};
use crate::{
    accounts::{self, Account},
    agents,
    chat::{context::Attachment, history, store, Destination, Transport, Usage},
    checkouts,
    providers::Message,
    util::{new_id, now_rfc3339},
};
use rusqlite::params;
use serde::Deserialize;
use serde_json::json;

pub(super) fn manifest(roots: Option<&native::Roots>, agent: Option<&str>) -> (Tool, String) {
    let mut d = definition();
    let mut info = String::from("Delegation · Review each destination and handoff");
    if let Some(r) = roots {
        let mut choices = vec!["current"];
        if let Some(other) = &r.alternate {
            choices.push("alternate");
            info.push_str(&format!(" · Alternate checkout {}", other.path));
        }
        d.schema["properties"]["checkout"] = json!({"type":"string","enum":choices,"description":"Choose a checkout for coding tools or a delegated agent."});
        if let Some(agent) = agent {
            info.push_str(&format!(
                " · Installed agent {agent} · One request, no tools"
            ));
            d.schema["properties"]["agent"] = json!({"type":"string","enum":[agent],"description":"Use the installed agent instead of a model. Specify checkout, requests=1 and tools=[]. Omit account and model."});
        }
    }
    (d, info)
}

fn definition() -> Tool {
    Tool {
        name: "delegate".into(),
        description: concat!(
            "Propose parallel research or coding tasks, one call per goal. Specify only needed tool names. ",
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
    checkout: Option<String>,
    agent: Option<String>,
    goal: String,
    tools: Vec<String>,
    seconds: u32,
    requests: u32,
    account: Option<String>,
    model: Option<String>,
    #[serde(default)]
    context: Vec<usize>,
}

struct Installed {
    plan: agents::Plan,
    snapshot: String,
}

struct Child {
    installed: Option<Installed>,
    account: Account,
    destination: Destination,
    title: String,
    prompt: String,
    artifact: Option<Attachment>,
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
        // Child authority is the intersection of the reviewed grant and
        // requested tools. A background delegate cannot change identities.
        if self.engine.headless() {
            let mode = super::policy::plan(&*self.engine.connection()?, &self.run)?.mode;
            if task.agent.is_some()
                || task.account.is_some()
                || task
                    .model
                    .as_ref()
                    .is_some_and(|m| m != &self.destination.model)
                || (!task.tools.is_empty() && mode != crate::automation::Mode::Unrestricted)
            {
                return Err(DENIED.into());
            }
        }
        let wants_native = task.tools.iter().any(|name| native::handles(name));
        let checkout = match task.checkout.as_deref() {
            Some(choice) => {
                let roots = catalog.roots.as_ref().ok_or(DENIED)?;
                let c = match choice {
                    "current" => roots.current.clone(),
                    "alternate" => roots.alternate.clone().ok_or(DENIED)?,
                    _ => return Err(DENIED.into()),
                };
                Some(c)
            }
            None if wants_native || task.agent.is_some() => {
                return Err("Choose a checkout for coding work.".into())
            }
            None => None,
        };
        let installed = if let Some(id) = &task.agent {
            if !task.tools.is_empty()
                || task.requests != 1
                || task.model.is_some()
                || task.account.is_some()
                || share.limits().spend_usd.is_some()
                || catalog
                    .options
                    .coding
                    .as_ref()
                    .and_then(native::Selection::agent)
                    != Some(id)
            {
                return Err("This agent requires one request, no tools and no spending cap. Use a model with native tools for restricted edits.".into());
            }
            let c = checkout.as_ref().ok_or(DENIED)?;
            let plan = agents::prepare(self.engine, id, c)?;
            Some(Installed {
                plan,
                snapshot: checkouts::snapshot(c)?,
            })
        } else {
            None
        };
        catalog.roots = checkout.map(|current| native::Roots {
            current,
            alternate: None,
        });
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
        let mut destination = Destination {
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            revision: account.revision,
            endpoint: account.endpoint.clone(),
            provider: account.provider,
            model,
            reasoning: None,
        };
        if let Some(job) = &installed {
            // Retain the authorizing account revision for revocation checks.
            // The different endpoint forces review before any later API send.
            destination.endpoint = format!("installed:{}", job.plan.id);
            destination.account_name = job.plan.identity.clone();
            destination.model = job.plan.label.clone();
        }
        let title = history::title(&task.goal);
        let mut prompt = task.goal;
        let artifact = self
            .artifact
            .as_ref()
            .and_then(|a| a.delegate(&task.context));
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
        // A delegate grant permits another model task. An installed
        // identity and other checkouts are separate, non-transitive choices.
        catalog.options.coding = catalog
            .options
            .coding
            .as_ref()
            .zip(catalog.roots.as_ref())
            .map(|(selection, r)| selection.for_child(&r.current));
        catalog.definitions = definitions;
        catalog.destinations = destinations;
        for (definition, description) in catalog
            .definitions
            .iter_mut()
            .zip(&mut catalog.destinations)
        {
            if native::handles(&definition.name) {
                let c = &catalog.roots.as_ref().ok_or(DENIED)?.current;
                *description = format!("{} · Ask · {}", definition.name, c.path);
            }
            if definition.name == "delegate" {
                (*definition, *description) = manifest(catalog.roots.as_ref(), None);
            }
        }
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
            installed,
            account,
            destination,
            title,
            prompt,
            artifact,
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
        let account = accounts::get(tx, &child.account.id)?;
        if child.installed.as_ref().map_or_else(
            || !child.destination.matches(&account),
            |_| !self.destination.matches(&account),
        ) {
            return Err(STALE.into());
        }
        let checkout = child.catalog.roots.as_ref().map(|r| &r.current);
        if let Some(c) = checkout {
            if checkouts::by_id(tx, &c.id)? != *c {
                return Err(STALE.into());
            }
        }
        if let Some(installed) = &child.installed {
            if self
                .catalog
                .as_ref()
                .and_then(|c| c.options.coding.as_ref())
                .and_then(native::Selection::agent)
                != Some(installed.plan.id.as_str())
            {
                return Err(STALE.into());
            }
        }
        // Persist the claim and the child together. A stale destination or
        // failed insert must leave no trace of a dispatched delegation.
        self.claim_in(tx, p)?;
        let now = now_rfc3339();
        tx.execute("INSERT INTO conversations(id,head,parent_id,relation,updated_at,title,project_id,temporary,checkout_id)
            SELECT ?1,?2,id,'child',?3,?4,project_id,temporary,?6 FROM conversations WHERE id=?5",
            params![chat,run,now,child.title,self.chat,checkout.map(|c|&c.id)]).map_err(sql)?;
        let sources: Vec<_> = child.artifact.iter().map(|a| &a.reference).collect();
        tx.execute("INSERT INTO runs(id,conversation_id,parent_run_id,actor,destination,context,status,activity,usage,created_at,tools,sources)
            VALUES(?1,?2,?3,'model',?4,'[]','pending','waiting',?5,?6,?7,?8)",
            params![
                run, chat, self.run,
                store::json(&child.destination).map_err(sql)?,
                store::json(&Usage::default()).map_err(sql)?,
                now, store::json(&child.catalog).map_err(sql)?,
                store::json(&sources).map_err(sql)?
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

    async fn drive_agent(&self, installed: Installed) -> Result<crate::chat::Chat, String> {
        let share = self.share.as_ref().ok_or(DENIED)?;
        let timer = share.timer(self.signal.clone());
        let mut usage = Usage::default();
        let mut text = String::new();
        let outcome=async {
            share.attach(self.engine,&self.run)?;
            let catalog=self.catalog.as_ref().ok_or(DENIED)?;
            let c=&catalog.roots.as_ref().ok_or(DENIED)?.current;
            let lease=self.writer(c).await?;
            let _slot=share.slot(self.cancel.clone()).await?;
            let check=||{
                if *self.cancel.borrow() || !share.live(){return Err("Stopped.".into())}
                let db=self.engine.connection()?;
                catalog.check(&db,&self.chat)?;
                native::allow_agent(&db,&self.chat)
            };
            check()?;
            if checkouts::snapshot(c)?!=installed.snapshot || agents::prepare(self.engine,&installed.plan.id,c)?!=installed.plan {return Err(STALE.to_string())}
            share.reserve(self.engine,&self.account,&self.destination.model)?;
            self.activity("running")?;
            check()?;
            let mut guard=native::ProcessLease(Some(lease));
            let result=self.supervise(agents::delegate(self.engine,&installed.plan,c,&self.messages[0].content,self.cancel.clone(),|progress|{
                // Adapter emits public progress only. No raw terminal stream.
                if progress.len()<=512 && super::safe(progress) {
                    text=progress.to_owned();
                    if let Ok(mut db)=self.engine.connection(){ let _=store::checkpoint(&mut db,&self.run,&text,&usage); }
                }
            },check)).await;
            if result.uncertain {return Err("Agent cleanup unconfirmed. Check running processes before recovering checkout ownership.".into())}
            guard.0.take();
            usage.input=result.input;
            usage.output=result.output;
            usage.cost=result.cost;
            if !result.text.is_empty() && super::safe(&result.text) && result.text.len()<=32768 {
                text=result.text;
            } else if result.success {return Err("Agent result withheld. Review locally.".into())}
            if !result.success {return Err("The installed agent did not complete.".into())}
            check()
        }.await;
        timer.abort();
        let (status, error) = if !share.live() {
            ("failed", Some("The time limit was reached."))
        } else if *self.cancel.borrow() {
            ("stopped", None)
        } else if let Err(ref e) = outcome {
            ("failed", Some(e.as_str()))
        } else {
            ("completed", None)
        };
        store::seal(
            &mut *self.engine.connection()?,
            &self.run,
            status,
            error,
            &text,
            &usage,
        )
        .map_err(sql)?;
        self.engine.load_chat(&self.chat)
    }

    pub(super) async fn delegate(&self, call: &Call) -> Result<String, String> {
        let child = match self.prepare_child(call) {
            Ok(child) => child,
            Err(reason) => return self.blocked(call, &reason).await,
        };
        let cross = child.installed.is_some() || !self.destination.matches(&child.account);
        let mut p = self.proposal(call)?;
        p.label = if child.installed.is_some() {
            "Delegate to installed agent"
        } else if child.catalog.roots.is_some() {
            "Delegate coding"
        } else {
            "Delegate research"
        }
        .into();
        p.scope = "Send once · Only the message and tools shown here".into();
        p.destination = target(&child.destination);
        p.arguments = json!({
            "request": call.arguments,
            "checkout": child.catalog.roots.as_ref().map(|r|&r.current.path),
            "agent": child.installed.as_ref().map(|i|&i.plan),
            "snapshot": child.installed.as_ref().map(|i|&i.snapshot),
            "message": child.prompt,
            "definitions": child.catalog.definitions,
            "destinations": child.catalog.destinations,
            "sharedLimits": child.catalog.options.limits
        });
        p.can_approve = true;
        if !self.permit(&mut p, false).await? {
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
            artifact: child.artifact,
            catalog: Some(child.catalog),
            share: Some(share),
            cancel: owner.cancel.clone(),
            signal: owner.tx.clone(),
        };
        let result = if let Some(installed) = child.installed {
            task.drive_agent(installed).await?
        } else {
            Box::pin(task.drive(&mut |_| {})).await?
        };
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
            if !self.permit(&mut inbound, false).await? {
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
