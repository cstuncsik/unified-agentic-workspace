//! All mutating transitions run under BEGIN IMMEDIATE. No provider, scheduler,
//! keychain, filesystem or subprocess call is made in these transactions.
use super::*;
use rusqlite::OptionalExtension;
use serde_json::Value;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Occurrence {
    id: String,
    schedule_id: String,
    version: i64,
    mode: String,
    kind: String,
    status: String,
    due: i64,
    missed: u32,
    started: Option<i64>,
    finished: Option<i64>,
    chat_id: Option<String>,
    error: Option<String>,
    output: String,
    usage: Option<Value>,
    actions: Value,
    stop_requested: bool,
}

pub(super) fn list(db: &Connection) -> Result<Vec<Occurrence>, String> {
    let mut q = db
        .prepare(
            "SELECT o.*,r.checkpoint,r.usage AS live_usage FROM occurrences o
        LEFT JOIN runs r ON r.id=o.id AND o.finished IS NULL ORDER BY o.rowid DESC",
        )
        .map_err(sql)?;
    let mut rows = q.query([]).map_err(sql)?;
    let mut history = vec![];
    while let Some(r) = rows.next().map_err(sql)? {
        let id: String = r.get("id").map_err(sql)?;
        let finished: Option<i64> = r.get("finished").map_err(sql)?;
        let actions = if finished.is_some() {
            decode(&r.get::<_, String>("actions").map_err(sql)?)?
        } else {
            scheduled::actions(db, &id)?
        };
        let usage = r
            .get::<_, Option<String>>("live_usage")
            .map_err(sql)?
            .or(r.get("usage").map_err(sql)?);
        history.push(Occurrence {
            id,
            schedule_id: r.get("schedule_id").map_err(sql)?,
            version: r.get("version").map_err(sql)?,
            mode: r.get("mode").map_err(sql)?,
            kind: r.get("kind").map_err(sql)?,
            status: r.get("status").map_err(sql)?,
            due: r.get("due").map_err(sql)?,
            missed: r.get("missed").map_err(sql)?,
            started: r.get("started").map_err(sql)?,
            finished,
            chat_id: r.get("chat_id").map_err(sql)?,
            error: r.get("error").map_err(sql)?,
            output: r
                .get::<_, Option<String>>("checkpoint")
                .map_err(sql)?
                .unwrap_or(r.get("output").map_err(sql)?),
            usage: usage.as_deref().map(decode).transpose()?,
            actions,
            stop_requested: r.get("stop_requested").map_err(sql)?,
        });
    }
    Ok(history)
}

fn cancel(tx: &Connection, id: &str) -> Result<(), String> {
    if tx
        .execute(
            "UPDATE occurrences SET stop_requested=1 WHERE id=?1 AND finished IS NULL",
            [id],
        )
        .map_err(sql)?
        != 1
    {
        return Err("This run has already finished.".into());
    }
    if tx
        .query_row(
            "SELECT owner IS NULL FROM occurrences WHERE id=?1",
            [id],
            |r| r.get(0),
        )
        .map_err(sql)?
    {
        scheduled::finish(tx, id, "stopped", None)?;
    }
    Ok(())
}

pub(super) fn stop_chat(engine: &Engine, run: &str) -> Result<(), String> {
    let mut db = engine.connection()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql)?;
    let root: Option<String> = tx
        .query_row(
            "SELECT occurrence FROM runs WHERE id=?1 AND occurrence IS NOT NULL
         AND status IN ('pending','streaming')",
            [run],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    if let Some(root) = root {
        if root == run {
            cancel(&tx, &root)?
        } else {
            tx.execute(
                "WITH RECURSIVE subtree(id) AS (
                    SELECT ?1 UNION ALL SELECT r.id FROM runs r JOIN subtree s ON r.parent_run_id=s.id
                ) UPDATE runs SET stop_requested=1 WHERE id IN subtree AND status IN ('pending','streaming')",
                [run],
            ).map_err(sql)?;
        }
    }
    tx.commit().map_err(sql)
}

pub(super) fn change(engine: &Engine, id: &str, action: &str) -> Result<(), String> {
    let mut db = engine.connection()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql)?;
    match action {
        "stop" => cancel(&tx, id)?,
        "pause" | "disable" => {
            let state = if action == "pause" {
                "paused"
            } else {
                "disabled"
            };
            let updated = tx
                .execute(
                    "UPDATE schedules SET state=?2 WHERE id=?1 AND state!='disabled'",
                    params![id, state],
                )
                .map_err(sql)?;
            if updated != 1 {
                return Err(STALE.into());
            }
            let pending = tx
                .prepare("SELECT id FROM occurrences WHERE schedule_id=?1 AND finished IS NULL")
                .map_err(sql)?
                .query_map([id], |r| r.get::<_, String>(0))
                .map_err(sql)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(sql)?;
            for run in pending {
                cancel(&tx, &run)?
            }
        }
        "resume" => {
            // A deliberate pause is not a sleep. Never run paused instants
            // (especially unrestricted actions) as a surprise on resume.
            let (raw, previous): (String, Option<i64>) = tx
                .query_row(
                    "SELECT plan,next FROM schedules WHERE id=?1 AND state='paused'",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(|_| STALE)?;
            let clock = now();
            let next = match previous {
                Some(at) if at <= clock => decode::<Plan>(&raw)?.timing.due(at, clock)?.next,
                other => other,
            };
            advance(&tx, id, next)?;
        }
        "retry" | "run" => {
            let retry = (action == "retry").then_some(id);
            let kind = if retry.is_some() { "retry" } else { "manual" };
            let n=tx.execute(
              "INSERT INTO occurrences(id,schedule_id,version,mode,kind,retry_of,due,status)
               SELECT ?1,s.id,s.version,json_extract(s.plan,'$.mode'),?2,?3,?4,'waiting'
               FROM schedules s WHERE s.state!='disabled' AND
               ((?3 IS NULL AND s.id=?5) OR EXISTS(SELECT 1 FROM occurrences old
                 WHERE old.id=?3 AND old.schedule_id=s.id AND old.version=s.version
                 AND old.status IN ('uncertain','stopped','failed','skipped')))
               AND NOT EXISTS(SELECT 1 FROM occurrences o WHERE o.schedule_id=s.id AND o.finished IS NULL)",
              params![new_id(),kind,retry,now(),id],
            ).map_err(sql)?;
            if n != 1 {
                return Err(
                    "Check that the automation is enabled, unchanged and has no pending runs."
                        .into(),
                );
            }
        }
        _ => return Err(STALE.into()),
    }
    tx.commit().map_err(sql)
}

fn advance(db: &Connection, id: &str, next: Option<i64>) -> Result<(), String> {
    db.execute(
        "UPDATE schedules SET next=?2,state=CASE WHEN ?2 IS NULL THEN 'finished' ELSE 'enabled' END WHERE id=?1",
        params![id,next],
    ).map_err(sql)?;
    Ok(())
}

fn enqueue(db: &Connection, clock: i64) -> Result<(), String> {
    let mut q = db
        .prepare(
            "SELECT s.id,s.version,s.plan,coalesce(w.due,s.next),w.id FROM schedules s
         LEFT JOIN occurrences w ON s.id=w.schedule_id AND w.finished IS NULL
         WHERE (w.id IS NULL AND s.state='enabled' AND s.next<=?1)
            OR (s.state IN ('enabled','finished') AND w.kind='scheduled'
                AND w.status='waiting' AND w.started IS NULL AND w.due<=?1)
         ORDER BY coalesce(w.due,s.next)",
        )
        .map_err(sql)?;
    let due = q
        .query_map([clock], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(sql)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql)?;
    for (id, version, raw, due, waiting) in due {
        let plan: Plan = decode(&raw)?;
        let tick = plan.timing.due(due, clock)?;
        let status = if tick.skip { "skipped" } else { "waiting" };
        if let Some(queued) = waiting {
            // The destination has stayed busy across multiple deadlines.
            // Keep one queue entry instead of dispatching a burst on unlock.
            db.execute(
                "UPDATE occurrences SET missed=?2,status=?3,finished=?4 WHERE id=?1",
                params![queued, tick.missed, status, tick.skip.then_some(clock)],
            )
            .map_err(sql)?;
        } else {
            // Re-saving a date can revisit an already claimed instant. Only
            // a manual attempt or an explicit retry may run it again.
            db.execute(
                "INSERT INTO occurrences(id,schedule_id,version,mode,kind,due,missed,status,finished)
                 VALUES(?1,?2,?3,json_extract(?4,'$.mode'),'scheduled',?5,?6,?7,?8)
                 ON CONFLICT(schedule_id,due) WHERE kind='scheduled' DO NOTHING",
                params![new_id(),id,version,raw,due,tick.missed,status,tick.skip.then_some(clock)],
            ).map_err(sql)?;
        }
        advance(db, &id, tick.next)?;
    }
    Ok(())
}

pub(crate) struct Job {
    pub id: String,
    pub plan: Plan,
    pub hash: String,
    pub agent: Option<agents::Plan>,
    pub seconds: u32,
    pub resume: bool,
}
pub(super) fn claim(engine: &Engine, owner: &str, clock: i64) -> Result<Option<Job>, String> {
    let mut db = engine.connection()?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql)?;
    enqueue(&tx, clock)?;
    let row = tx
        .query_row(
            "SELECT o.id,s.plan,s.grant_hash,s.agent,
             coalesce(o.remaining,json_extract(s.plan,'$.tools.limits.seconds')),
             o.chat_id IS NOT NULL
         FROM occurrences o JOIN schedules s ON s.id=o.schedule_id AND s.version=o.version
         WHERE o.status='waiting' AND o.stop_requested=0 AND s.state!='disabled'
           AND (o.kind!='scheduled' OR o.due<=?1 OR o.started IS NOT NULL)
           AND (o.kind!='scheduled' OR s.state!='paused')
           AND NOT EXISTS(
             SELECT 1 FROM occurrences p WHERE p.schedule_id=o.schedule_id
              AND p.id!=o.id AND p.status IN ('running','approval'))
           AND (NOT json_extract(s.plan,'$.append') OR NOT EXISTS(
             SELECT 1 FROM runs r WHERE r.conversation_id=json_extract(s.plan,'$.chatId')
              AND r.status IN ('pending','streaming') AND r.id!=o.id))
         ORDER BY o.chat_id IS NOT NULL DESC,o.due,o.rowid LIMIT 1",
            [clock],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, u32>(4)?,
                    r.get::<_, bool>(5)?,
                ))
            },
        )
        .optional()
        .map_err(sql)?;
    let Some((id, raw, hash, agent, seconds, resume)) = row else {
        tx.commit().map_err(sql)?;
        return Ok(None);
    };
    let job = Job {
        id,
        plan: decode(&raw)?,
        hash,
        agent: agent.as_deref().map(decode).transpose()?,
        seconds,
        resume,
    };
    tx.execute(
        "UPDATE occurrences SET status='running',started=coalesce(started,?2),
             heartbeat=?2,owner=?3,deadline=?2+?4 WHERE id=?1",
        params![job.id, clock, owner, seconds],
    )
    .map_err(sql)?;
    tx.commit().map_err(sql)?;
    Ok(Some(job))
}
