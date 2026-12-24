//! The worker uses the same projection, transcript, provider loop and tools as
//! interactive sends. Only the saved grant determines its input, never a draft.
use super::*;
use crate::{
    agents,
    automation::{self, queue::Job, Plan as Schedule, STALE},
    checkouts,
    util::now_rfc3339,
};
pub(crate) use context::Selection as Artifact;
use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn sql(_: rusqlite::Error) -> String {
    DATABASE.into()
}

pub(crate) fn owned(db: &Connection, id: &str) -> Result<bool, String> {
    db.query_row(
        "SELECT occurrence IS NOT NULL FROM runs WHERE id=?1",
        [id],
        |r| r.get(0),
    )
    .map_err(sql)
}

pub(crate) fn actions(db: &Connection, id: &str) -> Result<Value, String> {
    serde_json::to_value(tools::actions(db, id).map_err(sql)?).map_err(|_| DATABASE.into())
}

fn checkout(db: &Connection, p: &Schedule) -> Result<checkouts::Checkout, String> {
    let chat = p
        .chat_id
        .as_deref()
        .ok_or("Select a chat with an authorized checkout for the local agent.")?;
    tools::allow_agent(db, chat)?;
    checkouts::selected(db, chat)?.ok_or(STALE.into())
}

pub(crate) fn agent(engine: &Engine, p: &Schedule) -> Result<Option<agents::Plan>, String> {
    let Some(id) = &p.agent else { return Ok(None) };
    let c = checkout(&*engine.connection()?, p)?;
    agents::prepare(engine, id, &c).map(Some)
}

fn project(db: &Connection, p: &Schedule, agent: Option<&agents::Plan>) -> Result<Plan, String> {
    if p.prompt.trim().is_empty() || p.prompt.len() > 128 * 1024 {
        return Err("Enter a prompt up to 128 KiB.".into());
    }
    if p.append && p.chat_id.is_none() {
        return Err("Choose the result chat.".into());
    }
    if p.agent.as_ref() != agent.map(|a| &a.id) {
        return Err(STALE.into());
    }
    let input = SendInput {
        artifact: p.artifact.clone(),
        tools: Some(p.tools.clone()),
        chat_id: p.chat_id.clone(),
        fresh_from: None,
        fresh_replace: None,
        fresh: false,
        preserve_draft: true,
        head: None,
        replace: None,
        prompt: p.prompt.clone(),
        review_draft: false,
        account_id: p.account_id.clone(),
        revision: p.revision,
        model: p.model.clone(),
        reasoning: None,
    };
    let mut plan = Plan::project(db, &input, true, agent)?;
    if plan.temporary {
        return Err("Use a regular chat for automations.".into());
    }
    plan.review
        .tools
        .as_mut()
        .ok_or(STALE)?
        .validate_schedule(db, p)?;
    Ok(plan)
}
pub(crate) fn inspect(
    db: &Connection,
    p: &Schedule,
    agent: Option<&agents::Plan>,
) -> Result<Review, String> {
    Ok(project(db, p, agent)?.review)
}

fn selected(
    db: &Connection,
    p: &Schedule,
    agent: Option<&agents::Plan>,
    review: Option<&Review>,
) -> Result<(Plan, String), String> {
    let mut plan = project(db, p, agent)?;
    if review.is_some_and(|r| *r != plan.review) {
        return Err(STALE.into());
    }
    plan.select_sources(&p.sources)?;
    let root = if agent.is_some() {
        if plan
            .review
            .history
            .iter()
            .any(|h| h.message.image.is_some())
        {
            return Err("The local agent accepts only text.".into());
        }
        Some(checkout(db, p)?)
    } else {
        None
    };
    // Keep only a digest of the approved projection. Removed source bodies
    // cannot be recovered from schedule storage.
    let bytes = serde_json::to_vec(&(p, agent, root, &plan.review)).map_err(|_| DATABASE)?;
    Ok((plan, format!("{:x}", Sha256::digest(bytes))))
}
pub(crate) fn grant(
    db: &Connection,
    p: &Schedule,
    agent: Option<&agents::Plan>,
    review: Option<&Review>,
) -> Result<String, String> {
    selected(db, p, agent, review).map(|(_, hash)| hash)
}

// Rebuild the exact projection at every dispatch boundary, including after
// an approval or a wait for a checkout lease.
pub(super) fn check(db: &Connection, run: &str) -> Result<(), String> {
    let (raw,hash,agent):(String,String,Option<String>)=db.query_row(
        "SELECT s.plan,s.grant_hash,s.agent FROM runs r JOIN occurrences o ON r.occurrence=o.id
         JOIN schedules s ON o.schedule_id=s.id AND o.version=s.version
         WHERE r.id=?1 AND o.status='running' AND o.stop_requested=0 AND r.stop_requested=0
          AND o.deadline>unixepoch() AND s.state!='disabled' AND (o.kind!='scheduled' OR s.state!='paused')",
        [run],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(|_|STALE)?;
    let p = automation::decode(&raw)?;
    let agent = agent.as_deref().map(automation::decode).transpose()?;
    if grant(db, &p, agent.as_ref(), None)? != hash {
        return Err(STALE.into());
    }
    Ok(())
}

fn begin(engine: &Engine, job: &Job) -> Result<(Plan, String), String> {
    let mut db = engine.connection()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql)?;
    let p = &job.plan;
    let (mut plan, hash) = selected(&tx, p, job.agent.as_ref(), None)?;
    if hash != job.hash {
        return Err(STALE.into());
    }
    let chat = if job.resume {
        tx.query_row(
            "SELECT conversation_id FROM runs WHERE id=?1 AND status IN ('streaming','pending')",
            [&job.id],
            |r| r.get::<_, String>(0),
        )
        .map_err(sql)?
    } else if p.append {
        p.chat_id.clone().ok_or(STALE)?
    } else {
        new_id()
    };
    if !p.append {
        plan.review.tools.as_mut().ok_or(STALE)?.membership = 0;
    }
    if !job.resume {
        let now = now_rfc3339();
        let mut parent: Option<String> = None;
        if p.append {
            parent = tx
                .query_row(
                    "SELECT head FROM conversations WHERE id=?1 AND NOT EXISTS(
               SELECT 1 FROM runs WHERE conversation_id=?1 AND status IN ('pending','streaming'))",
                    [&chat],
                    |r| r.get(0),
                )
                .optional()
                .map_err(sql)?
                .ok_or(BUSY)?;
            tx.execute(
                "UPDATE conversations SET head=?1,updated_at=?2 WHERE id=?3",
                params![job.id, now, chat],
            )
            .map_err(sql)?;
        } else {
            tx.execute("INSERT INTO conversations(id,title,head,updated_at,project_id,checkout_id)
              SELECT ?1,?2,?3,?4,c.project_id,CASE WHEN ?6 THEN c.checkout_id END FROM (SELECT 1) LEFT JOIN conversations c ON c.id=?5",
              params![chat,p.name,job.id,now,p.chat_id,plan.review.tools.as_ref().is_some_and(|t|t.has_checkout()) || job.agent.is_some()]).map_err(sql)?;
        }
        tx.execute("INSERT INTO runs(id,conversation_id,parent,destination,context,status,usage,created_at,sources,tools,actor,occurrence,root_run)
        VALUES(?1,?2,?3,?4,'[]','pending',?5,?6,?7,?8,'automation',?1,?1)",
        params![job.id,chat,parent,store::json(&plan.review.destination).map_err(sql)?,store::json(&Usage::default()).map_err(sql)?,now,
            store::json(&plan.sources()).map_err(sql)?,store::json(&plan.review.tools).map_err(sql)?]).map_err(sql)?;
        tx.execute(
            "UPDATE occurrences SET chat_id=?2 WHERE id=?1",
            params![job.id, chat],
        )
        .map_err(sql)?;
        store::part(&tx, &job.id, "user", &p.prompt).map_err(sql)?;
        store::event(&tx, &job.id, "pending").map_err(sql)?;
        files::record(&tx, &job.id, &plan.file_ids()).map_err(sql)?;
    }
    check(&tx, &job.id)?;
    tx.commit().map_err(sql)?;
    Ok((plan, chat))
}

pub(crate) const BUSY: &str = "Conversation is busy.";
pub(crate) const PAUSED: &str = "Waiting for your decision.";

pub(crate) async fn execute(engine: &Engine, job: &Job) -> Result<(), String> {
    let owner = engine.active.enter(&job.id, None)?;
    let (plan, chat) = begin(engine, job)?;
    let artifact = plan.artifact();
    let mut messages: Vec<_> = plan.review.history.into_iter().map(|p| p.message).collect();
    messages.push(Message {
        role: "user".into(),
        content: job.plan.prompt.clone(),
        image: None,
    });
    if let Some(agent) = &job.agent {
        return local(engine, job, agent, &messages, owner.cancel.clone()).await;
    }
    let catalog = plan.review.tools.ok_or(STALE)?;
    let mut share = catalog.share(&job.id);
    if job.resume {
        share.restore(engine, job.seconds)?
    }
    tools::Execution {
        engine,
        transport: &Http,
        run: job.id.clone(),
        chat,
        account: plan.account,
        destination: plan.review.destination,
        messages,
        artifact,
        catalog: Some(catalog),
        share: Some(share),
        cancel: owner.cancel.clone(),
        signal: owner.tx.clone(),
    }
    .drive(&mut |_| {})
    .await
    .map(|_| ())
}

async fn local(
    engine: &Engine,
    job: &Job,
    agent: &agents::Plan,
    messages: &[Message],
    cancel: watch::Receiver<bool>,
) -> Result<(), String> {
    let target = checkout(&*engine.connection()?, &job.plan)?;
    let prompt = messages
        .iter()
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let profile = engine.profile().clone();
    let c = target.clone();
    let stop = cancel.clone();
    let lease = tokio::task::spawn_blocking(move || {
        checkouts::acquire(
            &profile,
            &c,
            || *stop.borrow() || stop.has_changed().is_err(),
            || {},
        )
    })
    .await
    .map_err(|_| STALE)??;
    let mut guard = tools::ProcessLease(Some(lease));
    let outcome = agents::delegate(
        engine,
        agent,
        &target,
        &prompt,
        cancel.clone(),
        |_| {},
        || check(&*engine.connection()?, &job.id),
    )
    .await;
    if outcome.uncertain {
        return Err(
            "Agent cleanup unconfirmed. Inspect processes before recovering the checkout.".into(),
        );
    }
    guard.0.take();
    let status = if *cancel.borrow() {
        "stopped"
    } else if outcome.success {
        "completed"
    } else {
        "failed"
    };
    let usage = Usage {
        input: outcome.input,
        output: outcome.output,
        cost: outcome.cost,
        ..Usage::default()
    };
    store::seal(
        &mut *engine.connection()?,
        &job.id,
        status,
        (!outcome.success).then_some("Local agent unavailable or interrupted. Check capabilities."),
        &outcome.text,
        &usage,
    )
    .map_err(sql)
}

// Seal orphaned turns and snapshot a result independent of the transcript.
// The caller owns either the worker lock or an unowned paused occurrence.
pub(crate) fn finish(
    db: &Connection,
    id: &str,
    status: &str,
    error: Option<&str>,
) -> Result<(), String> {
    let mut q=db.prepare("SELECT id,checkpoint,usage FROM runs WHERE occurrence=?1 AND status IN ('pending','streaming')").map_err(sql)?;
    let active = q
        .query_map([id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(sql)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql)?;
    for (turn, text, usage) in active {
        let seal = match status {
            "stopped" | "failed" => status,
            _ => "interrupted",
        };
        store::seal_in(db, &turn, seal, error, &text, &automation::decode(&usage)?).map_err(sql)?;
    }
    let saved = actions(db, id)?;
    db.execute("UPDATE occurrences SET
        status=CASE WHEN EXISTS(SELECT 1 FROM actions a JOIN runs r ON r.id=a.run_id WHERE r.occurrence=?1 AND a.status='uncertain') THEN 'uncertain'
          ELSE coalesce((SELECT status FROM runs WHERE id=?1 AND status!='interrupted'),?2) END,
        finished=unixepoch(),error=coalesce((SELECT error FROM runs WHERE id=?1),?3),
        output=coalesce((SELECT body FROM message_parts WHERE run_id=?1 AND role='assistant' AND position=0),''),
        usage=(SELECT usage FROM runs WHERE id=?1),actions=?4,continuation=NULL,owner=NULL WHERE id=?1",
        params![id,status,error,saved.to_string()]).map_err(sql)?;
    Ok(())
}
