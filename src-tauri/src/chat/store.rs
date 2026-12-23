//! SQLite access stays synchronous. Transactions never span provider or keychain I/O.
use super::{Chat, Destination, Summary, Turn, Usage};
use crate::util::now_rfc3339;
use rusqlite::{params, Connection, Result, Row};
use serde::{de::DeserializeOwned, Serialize};

fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| rusqlite::Error::InvalidQuery)
}

fn decode<T: DeserializeOwned>(row: &Row, col: &str) -> Result<T> {
    serde_json::from_str(&row.get::<_, String>(col)?).map_err(|_| rusqlite::Error::InvalidQuery)
}

pub fn list(db: &Connection) -> Result<Vec<Summary>> {
    let mut q = db.prepare(
        "WITH RECURSIVE path(chat,run) AS (
             SELECT id,head FROM conversations
             UNION ALL
             SELECT chat,r.parent FROM path JOIN runs r ON r.id=run WHERE r.parent IS NOT NULL
         )
         SELECT c.id, substr(m.body,1,80) FROM conversations c
         JOIN path ON path.chat=c.id JOIN runs r ON path.run=r.id AND r.parent IS NULL
         JOIN message_parts m ON m.run_id=r.id AND m.role='user' AND m.position=0
         ORDER BY c.updated_at DESC, c.rowid DESC",
    )?;
    let rows = q.query_map([], |row| {
        Ok(Summary {
            id: row.get(0)?,
            preview: row.get(1)?,
        })
    })?;
    rows.collect()
}

pub fn load(db: &Connection, id: &str) -> Result<Chat> {
    // Load only the visible path. Other variants contribute their usage,
    // without transferring their text to the webview or the next provider.
    let mut q = db.prepare(
        "WITH RECURSIVE path(id,depth) AS (
            SELECT head,0 FROM conversations WHERE id=?1
            UNION ALL
            SELECT parent,depth+1 FROM runs JOIN path USING(id) WHERE parent IS NOT NULL
         )
         SELECT r.id,r.status,r.destination,r.usage,r.error,p.body AS prompt,
                coalesce(a.body,r.checkpoint) AS reply,
                (SELECT json_group_array(v.id ORDER BY v.rowid) FROM runs v
                  WHERE v.conversation_id=?1 AND v.parent IS r.parent) AS variants
         FROM path JOIN runs r USING(id)
         JOIN message_parts p ON p.run_id=r.id AND p.role='user' AND p.position=0
         LEFT JOIN message_parts a ON a.run_id=r.id AND a.role='assistant' AND a.position=0
         ORDER BY path.depth DESC",
    )?;
    let turns = q
        .query_map([id], |row| {
            Ok(Turn {
                run_id: row.get("id")?,
                prompt: row.get("prompt")?,
                text: row.get("reply")?,
                status: row.get("status")?,
                error: row.get("error")?,
                destination: decode(row, "destination")?,
                usage: decode(row, "usage")?,
                variants: decode(row, "variants")?,
            })
        })?
        .collect::<Result<_>>()?;
    let mut q = db.prepare("SELECT usage FROM runs WHERE conversation_id=?1")?;
    let mut usage = q.query_map([id], |r| decode::<Usage>(r, "usage"))?;
    let first = usage.next().ok_or(rusqlite::Error::QueryReturnedNoRows)??;
    let total = usage.try_fold(first, |acc, next| next.map(|n| acc.combine(n)))?;
    Ok(Chat {
        id: id.to_owned(),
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

pub fn manifest(db: &Connection, run: &str) -> Result<Vec<String>> {
    db.query_row("SELECT context FROM runs WHERE id=?1", [run], |r| {
        decode(r, "context")
    })
}

fn event(db: &Connection, run: &str, status: &str) -> Result<()> {
    db.execute(
        "INSERT INTO run_events SELECT ?1,count(*),?2,?3 FROM run_events WHERE run_id=?1",
        params![run, status, now_rfc3339()],
    )?;
    Ok(())
}

fn part(db: &Connection, run: &str, role: &str, body: &str) -> Result<()> {
    db.execute(
        "INSERT INTO message_parts(id,run_id,role,body) VALUES(?1,?2,?3,?4)",
        params![format!("{run}/{role}"), run, role, body],
    )?;
    Ok(())
}

pub struct Pending<'a> {
    pub chat: &'a str,
    pub run: &'a str,
    pub parent: Option<&'a str>,
    pub prompt: &'a str,
    pub destination: &'a Destination,
    pub context: Vec<&'a str>,
}

pub fn begin(db: &mut Connection, pending: Pending) -> Result<Chat> {
    let tx = db.transaction()?;
    let now = now_rfc3339();
    let Pending {
        chat,
        run,
        parent,
        prompt,
        destination,
        context,
    } = pending;
    tx.execute(
        "INSERT INTO conversations(id,head,updated_at) VALUES(?1,?2,?3)
         ON CONFLICT(id) DO UPDATE SET head=excluded.head,updated_at=excluded.updated_at",
        params![chat, run, now],
    )?;
    tx.execute(
        "INSERT INTO runs(id,conversation_id,parent,destination,context,status,usage,created_at)
         VALUES(?1,?2,?3,?4,?5,'pending',?6,?7)",
        params![
            run,
            chat,
            parent,
            json(destination)?,
            json(&context)?,
            json(&Usage::default())?,
            now
        ],
    )?;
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
    let active = tx.execute(
        "UPDATE runs SET status=?2,checkpoint='',error=?3,usage=?4
         WHERE id=?1 AND status IN ('pending','streaming')",
        params![run, status, error, json(usage)?],
    )?;
    if active == 1 {
        part(&tx, run, "assistant", text)?;
        event(&tx, run, status)?;
    }
    tx.commit()
}

/// Recovery is a local state transition. No adapter or credential access.
pub fn recover(db: &mut Connection) -> Result<()> {
    let active = db
        .prepare("SELECT id,checkpoint,usage FROM runs WHERE status IN ('pending','streaming')")?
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
