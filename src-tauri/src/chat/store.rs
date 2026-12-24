//! SQLite access stays synchronous. Transactions never span provider or keychain I/O.
use super::{
    artifacts, context::Reference, files, history, Chat, Draft, Plan, SendInput, Summary, Turn,
    Usage,
};
use crate::util::now_rfc3339;
use rusqlite::{params, Connection, Result, Row};
use serde::{de::DeserializeOwned, Serialize};
use std::collections::HashSet;

pub(super) fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| rusqlite::Error::InvalidQuery)
}

fn decode<T: DeserializeOwned>(row: &Row, col: &str) -> Result<T> {
    serde_json::from_str(&row.get::<_, String>(col)?).map_err(|_| rusqlite::Error::InvalidQuery)
}

pub fn list(db: &Connection) -> Result<Vec<Summary>> {
    let mut q = db.prepare(
        "SELECT c.id,c.title,c.checkout_id,c.project_id,c.temporary,c.parent_id,c.relation,c.fork_point,c.starred,c.archived,c.expanded,
                r.status,r.activity,p.selected_chat IS c.id AS selected
         FROM conversations c CROSS JOIN local_profile p LEFT JOIN runs r ON c.head=r.id
         ORDER BY c.updated_at DESC, c.rowid DESC",
    )?;
    let rows = q.query_map([], |row| {
        Ok(Summary {
            checkout_id: row.get("checkout_id")?,
            activity: row.get("activity")?,
            id: row.get("id")?,
            preview: row.get("title")?,
            project_id: row.get("project_id")?,
            temporary: row.get("temporary")?,
            parent_id: row.get("parent_id")?,
            relation: row.get("relation")?,
            fork_point: row.get("fork_point")?,
            starred: row.get("starred")?,
            archived: row.get("archived")?,
            expanded: row.get("expanded")?,
            selected: row.get("selected")?,
            status: row.get("status")?,
        })
    })?;
    rows.collect()
}

pub(super) fn draft(row: &Row) -> Result<Draft> {
    Ok(Draft {
        text: row.get(0)?,
        selection: row.get(1)?,
        review: row.get(2)?,
    })
}

pub fn load(db: &Connection, id: &str) -> Result<Chat> {
    let draft = db.query_row(
        "SELECT draft,draft_selection,review_draft FROM conversations WHERE id=?1",
        [id],
        draft,
    )?;
    // Inherited turns have stable source IDs, but no local run or variants.
    // Load only the visible path. Other variants contribute their usage,
    // without transferring their text to the webview or the next provider.
    let mut q = db.prepare(
        "WITH RECURSIVE path(id,depth) AS (
            SELECT head,0 FROM conversations WHERE id=?1
            UNION ALL
            SELECT parent,depth+1 FROM runs JOIN path USING(id) WHERE parent IS NOT NULL
         )
         SELECT f.source_run AS id,f.status,f.destination,f.usage,f.error,f.prompt,f.reply,
                json_array(f.source_run) AS variants,1 AS inherited,
                f.prompt_only,f.prompt_excluded,f.reply_excluded,f.sources,f.position AS pos,
                f.calls,NULL AS activity,NULL AS parent_run_id,NULL AS parent_chat_id,NULL AS budget
         FROM fork_turns f WHERE f.conversation_id=?1
         UNION ALL
         SELECT r.id,r.status,r.destination,r.usage,r.error,p.body,coalesce(a.body,r.checkpoint),
                (SELECT json_group_array(v.id ORDER BY v.rowid) FROM runs v
                  WHERE v.conversation_id=?1 AND v.parent IS r.parent),
                0,0,0,0,r.sources,-path.depth,
                NULL,r.activity,r.parent_run_id,(SELECT conversation_id FROM runs WHERE id=r.parent_run_id),r.budget
         FROM path JOIN runs r USING(id)
         JOIN message_parts p ON p.run_id=r.id AND p.role='user' AND p.position=0
         LEFT JOIN message_parts a ON a.run_id=r.id AND a.role='assistant' AND a.position=0
         ORDER BY inherited DESC,pos ASC",
    )?;
    let mut turns = q
        .query_map([id], |row| {
            let run_id: String = row.get("id")?;
            let sources: Vec<Reference> = decode(row, "sources")?;
            let artifact_reply =
                sources.iter().any(Reference::artifact) || artifacts::generated(db, id, &run_id)?;
            Ok(Turn {
                artifact_reply,
                calls: if row.get::<_, bool>("inherited")? {
                    decode(row, "calls")?
                } else {
                    super::tools::actions(db, &run_id)?
                },
                activity: row.get("activity")?,
                parent_run_id: row.get("parent_run_id")?,
                parent_chat_id: row.get("parent_chat_id")?,
                budget: if row.get::<_, Option<String>>("budget")?.is_some() {
                    Some(decode(row, "budget")?)
                } else {
                    None
                },
                run_id,
                sources,
                prompt: row.get("prompt")?,
                text: row.get("reply")?,
                status: row.get("status")?,
                error: row.get("error")?,
                destination: decode(row, "destination")?,
                usage: decode(row, "usage")?,
                variants: decode(row, "variants")?,
                inherited: row.get("inherited")?,
                prompt_only: row.get("prompt_only")?,
                prompt_excluded: row.get("prompt_excluded")?,
                reply_excluded: row.get("reply_excluded")?,
            })
        })?
        .collect::<Result<Vec<_>>>()?;
    // Excluded messages stay visible. Use the most recent sharing choices
    // even when a new fork stops *before* the turn that made the exclusions.
    if let Some((head, prefix)) = turns.split_last_mut() {
        if !head.inherited {
            let shared: HashSet<_> = manifest(db, &head.run_id)?.into_iter().collect();
            for turn in prefix {
                turn.prompt_excluded = !shared.contains(&format!("{}/user", turn.run_id));
                turn.reply_excluded = !turn.text.is_empty()
                    && !shared.contains(&format!("{}/assistant", turn.run_id));
            }
        }
    }
    // A different variant may have been selected when a message was
    // excluded. Reflect those decisions in the transcript and fork snapshot.
    let suppressed = exclusions(db, id)?;
    for turn in &mut turns {
        // A reply converted to an artifact, a partial proposal and a
        // delegation prompt can all duplicate the exact source. Retain the
        // transcript without automatically forwarding another revision.
        turn.prompt_excluded |= turn.sources.iter().any(Reference::delegated)
            || suppressed.contains(&format!("{}/user", turn.run_id));
        turn.reply_excluded |= (turn.artifact_reply && !turn.text.is_empty())
            || suppressed.contains(&format!("{}/assistant", turn.run_id));
    }
    let mut q = db.prepare("SELECT usage FROM runs WHERE conversation_id=?1")?;
    let mut usage = q.query_map([id], |r| decode::<Usage>(r, "usage"))?;
    let first = usage.next().transpose()?.unwrap_or_default();
    let total = usage.try_fold(first, |acc, next| next.map(|n| acc.combine(n)))?;
    Ok(Chat {
        id: id.to_owned(),
        draft,
        turns,
        usage: total,
    })
}

pub fn select(db: &Connection, id: &str, run: &str) -> Result<Chat> {
    // Reopen the latest continuation of the selected variant.
    let changed = db.execute(
        "WITH RECURSIVE branch(id) AS (
            SELECT id FROM runs WHERE conversation_id=?1 AND id=?2
            UNION ALL
            SELECT r.id FROM runs r JOIN branch b ON r.parent=b.id
         )
         UPDATE conversations SET head=(
            SELECT id FROM runs JOIN branch USING(id) ORDER BY runs.rowid DESC LIMIT 1
         ), updated_at=?3 WHERE id=?1 AND EXISTS(SELECT 1 FROM branch)
         AND NOT EXISTS(SELECT 1 FROM runs WHERE conversation_id=?1 AND status IN ('pending','streaming'))",
        params![id, run, now_rfc3339()])?;
    if changed != 1 {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }
    load(db, id)
}

pub fn exclusions(db: &Connection, chat: &str) -> Result<HashSet<String>> {
    let mut query = db.prepare_cached("SELECT part_id FROM exclusions WHERE chat_id=?1")?;
    let rows = query.query_map([chat], |r| r.get(0))?;
    rows.collect()
}

pub fn manifest(db: &Connection, run: &str) -> Result<Vec<String>> {
    db.query_row("SELECT context FROM runs WHERE id=?1", [run], |r| {
        decode(r, "context")
    })
}

pub(super) fn event(db: &Connection, run: &str, status: &str) -> Result<()> {
    db.execute(
        "INSERT INTO run_events SELECT ?1,count(*),?2,?3 FROM run_events WHERE run_id=?1",
        params![run, status, now_rfc3339()],
    )?;
    Ok(())
}

pub(super) fn part(db: &Connection, run: &str, role: &str, body: &str) -> Result<()> {
    db.execute(
        "INSERT INTO message_parts(id,run_id,role,body) VALUES(?1,?2,?3,?4)",
        params![format!("{run}/{role}"), run, role, body],
    )?;
    Ok(())
}

pub struct Pending<'a> {
    pub chat: &'a str,
    pub run: &'a str,
    pub plan: &'a Plan,
    pub input: &'a SendInput,
}

pub fn begin(tx: rusqlite::Transaction<'_>, pending: Pending) -> Result<Chat> {
    let now = now_rfc3339();
    let Pending {
        chat,
        run,
        plan,
        input,
    } = pending;
    let prompt = &input.prompt;
    // Consume exactly the submitted draft with the pending run. Newer typing,
    // a saved draft during edit or retry, and other chats are independent.
    if input.replace.is_none() && !input.preserve_draft {
        if let Some(id) = input.chat_id.as_ref().or(input.fresh_from.as_ref()) {
            tx.execute(
                "UPDATE conversations SET draft='',draft_selection='',review_draft=0
                 WHERE id=?1 AND draft=?2",
                params![id, prompt],
            )?;
        } else {
            tx.execute(
                "UPDATE local_profile SET new_draft='',new_draft_selection='' WHERE new_draft=?1",
                [prompt],
            )?;
        }
    }
    tx.execute(
        "INSERT INTO conversations(id,head,updated_at,title,temporary) VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT(id) DO UPDATE SET head=excluded.head,updated_at=excluded.updated_at,
            title=CASE WHEN head IS NULL AND NOT manual_title AND relation!='fork'
                       THEN excluded.title ELSE title END",
        params![chat, run, now, history::title(prompt), plan.temporary],
    )?;
    if input.chat_id.is_none() {
        tx.execute("UPDATE local_profile SET selected_chat=?1", [chat])?;
    }
    tx.execute(
        "INSERT INTO runs(id,conversation_id,parent,destination,context,status,usage,created_at,sources)
         VALUES(?1,?2,?3,?4,?5,'pending',?6,?7,?8)",
        params![
            run,
            chat,
            plan.parent,
            json(&plan.review.destination)?,
            json(&plan.history_ids())?,
            json(&Usage::default())?,
            now,
            json(&plan.sources())?,
        ],
    )?;
    if let Some(tools) = &plan.review.tools {
        tx.execute(
            "UPDATE runs SET tools=?2,activity='waiting' WHERE id=?1",
            params![run, json(tools)?],
        )?;
    }
    files::record(&tx, run, &plan.file_ids())?;
    for id in &plan.exclusions {
        tx.execute(
            "INSERT OR IGNORE INTO exclusions(chat_id,part_id) VALUES(?1,?2)",
            [chat, id],
        )?;
    }
    part(&tx, run, "user", prompt)?;
    event(&tx, run, "pending")?;
    let snapshot = load(&tx, chat)?;
    tx.commit()?;
    Ok(snapshot)
}

pub fn checkpoint(db: &mut Connection, run: &str, text: &str, usage: &Usage) -> Result<()> {
    let tx = db.transaction()?;
    if tx.execute(
        "UPDATE runs SET status='streaming' WHERE id=?1 AND status='pending'",
        [run],
    )? == 1
    {
        event(&tx, run, "streaming")?;
    }
    tx.execute(
        "UPDATE runs SET checkpoint=?2,usage=?3 WHERE id=?1 AND status='streaming'",
        params![run, text, json(usage)?],
    )?;
    tx.commit()
}

pub fn seal(
    db: &mut Connection,
    run: &str,
    status: &str,
    error: Option<&str>,
    text: &str,
    usage: &Usage,
) -> Result<()> {
    let tx = db.transaction()?;
    seal_in(&tx, run, status, error, text, usage)?;
    tx.commit()
}

pub(super) fn seal_in(
    tx: &Connection,
    run: &str,
    status: &str,
    error: Option<&str>,
    text: &str,
    usage: &Usage,
) -> Result<()> {
    let active = tx.execute(
        "UPDATE runs SET status=?2,activity=NULL,checkpoint='',error=?3,usage=?4
         WHERE id=?1 AND status IN ('pending','streaming')",
        params![run, status, error, json(usage)?],
    )?;
    if active == 1 {
        super::tools::interrupt(tx, run)?;
        part(tx, run, "assistant", text)?;
        if status == "completed" {
            // Only the accepted manifest can request a revision. Seal it
            // with the reply so recovery never replays a proposal.
            let sources: Vec<Reference> =
                tx.query_row("SELECT sources FROM runs WHERE id=?1", [run], |row| {
                    decode(row, "sources")
                })?;
            if let Some((id, base)) = sources.iter().find_map(Reference::revision) {
                artifacts::propose(tx, run, id, base, text)?;
            }
        }
        event(tx, run, status)?;
    }
    Ok(())
}

/// Recovery is a local state transition. No adapter or credential access.
pub fn recover(db: &mut Connection) -> Result<()> {
    files::recover(db)?;
    let active = db
        .prepare("SELECT id,checkpoint,usage FROM runs WHERE occurrence IS NULL AND status IN ('pending','streaming')")?
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                decode::<Usage>(row, "usage")?,
            ))
        })?
        .collect::<Result<Vec<_>>>()?;
    for (run, text, usage) in active {
        seal(db, &run, "interrupted", None, &text, &usage)?;
    }
    Ok(())
}
