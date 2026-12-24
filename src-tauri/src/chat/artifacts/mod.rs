//! Editable drafts and immutable saved versions have independent lifetimes.
//! Each lookup requires the owning conversation, including in a fork.
mod messages;
#[cfg(test)]
mod tests;

use super::{Destination, Engine, DATABASE};
use crate::util::{new_id, now_rfc3339};
use rusqlite::{params, Connection, Result as SqlResult, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};

pub(super) use messages::{fork, generated, propose};
const GONE: &str = "This version is unavailable in this chat. Reopen the artifact.";
const STALE: &str = "The artifact changed elsewhere. Reopen it to compare your changes.";
pub(crate) const MAX_SOURCE: usize = 256 * 1024;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Markdown,
    Code,
    Html,
    React,
    Svg,
    Mermaid,
}

impl Format {
    fn name(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Code => "code",
            Self::Html => "html",
            Self::React => "react",
            Self::Svg => "svg",
            Self::Mermaid => "mermaid",
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Link {
    run_id: String,
    revision_id: String,
    number: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    chat_id: String,
    id: String,
    title: String,
    format: String,
    selected: String,
    dirty: bool,
    links: Vec<Link>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Revision {
    id: String,
    number: i64,
    base: Option<String>,
    format: String,
    source: String,
    kind: String,
    created_at: String,
    run_id: Option<String>,
    origin_local: bool,
    destination: Option<Destination>,
    conflict: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    #[serde(flatten)]
    summary: Summary,
    draft_version: i64,
    draft: Option<String>,
    draft_base: Option<String>,
    revisions: Vec<Revision>,
}

pub(crate) struct Shared {
    pub title: String,
    pub format: String,
    pub number: i64,
    pub source: String,
    pub selected: String,
}

/// Context and export always name an immutable revision. Do not fall back to
/// the selected version or expose draft text in either path.
pub(crate) fn share(
    db: &Connection,
    chat: &str,
    artifact: &str,
    revision: &str,
) -> Result<Shared, String> {
    db.query_row(
        "SELECT a.title,r.format,r.number,r.source,a.selected
         FROM artifacts a JOIN artifact_revisions r ON a.id=r.artifact_id AND a.chat_id=r.chat_id
         WHERE a.chat_id=?1 AND a.id=?2 AND r.id=?3",
        [chat, artifact, revision],
        |r| {
            Ok(Shared {
                title: r.get(0)?,
                format: r.get(1)?,
                number: r.get(2)?,
                source: r.get(3)?,
                selected: r.get(4)?,
            })
        },
    )
    .map_err(|_| GONE.into())
}

fn summary(db: &Connection, row: &Row) -> SqlResult<Summary> {
    let chat_id: String = row.get("chat_id")?;
    let id: String = row.get("id")?;
    let mut query = db.prepare_cached(
        "SELECT run_id,id,number FROM artifact_revisions
         WHERE chat_id=?1 AND artifact_id=?2 AND run_id IS NOT NULL ORDER BY number",
    )?;
    let links = query
        .query_map([&chat_id, &id], |r| {
            Ok(Link {
                run_id: r.get(0)?,
                revision_id: r.get(1)?,
                number: r.get(2)?,
            })
        })?
        .collect::<SqlResult<_>>()?;
    Ok(Summary {
        chat_id,
        id,
        links,
        title: row.get("title")?,
        format: row.get("format")?,
        selected: row.get("selected")?,
        dirty: row.get("dirty")?,
    })
}

const SUMMARY: &str =
    "SELECT a.chat_id,a.id,a.title,a.selected,a.draft IS NOT NULL AS dirty,r.format
     FROM artifacts a JOIN artifact_revisions r
     ON r.chat_id=a.chat_id AND r.artifact_id=a.id AND r.id=a.selected
     WHERE a.chat_id=?1";

fn load(db: &Connection, chat: &str, id: &str) -> SqlResult<Document> {
    let summary = db.query_row(&format!("{SUMMARY} AND a.id=?2"), [chat, id], |r| {
        summary(db, r)
    })?;
    let (draft_version, draft, draft_base) = db.query_row(
        "SELECT draft_version,draft,draft_base FROM artifacts WHERE chat_id=?1 AND id=?2",
        [chat, id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    // A fork may pin a version shared from another variant. Its attribution
    // survives even when the originating reply is outside this snapshot.
    let mut query = db.prepare(
        "SELECT r.*,
            (EXISTS(SELECT 1 FROM runs WHERE conversation_id=?1 AND id=r.run_id)
             OR EXISTS(SELECT 1 FROM fork_turns WHERE conversation_id=?1
                       AND source_run=r.run_id AND NOT prompt_only)) AS origin_local
         FROM artifact_revisions r WHERE r.chat_id=?1 AND r.artifact_id=?2 ORDER BY r.number",
    )?;
    let revisions = query
        .query_map([chat, id], |r| {
            Ok(Revision {
                id: r.get("id")?,
                number: r.get("number")?,
                base: r.get("base")?,
                format: r.get("format")?,
                source: r.get("source")?,
                kind: r.get("kind")?,
                created_at: r.get("created_at")?,
                run_id: r.get("run_id")?,
                origin_local: r.get("origin_local")?,
                destination: r
                    .get::<_, Option<String>>("destination")?
                    .map(|s| serde_json::from_str(&s).map_err(|_| rusqlite::Error::InvalidQuery))
                    .transpose()?,
                conflict: r.get("conflict")?,
            })
        })?
        .collect::<SqlResult<_>>()?;
    Ok(Document {
        summary,
        draft_version,
        draft,
        draft_base,
        revisions,
    })
}

fn validate(source: &str) -> Result<(), String> {
    if source.len() > MAX_SOURCE || source.contains('\0') {
        return Err("Keep artifact source under 256 KiB and remove any NUL characters.".into());
    }
    Ok(())
}

struct Edit<'a> {
    format: &'a str,
    source: &'a str,
    base: Option<&'a str>,
    kind: &'static str,
    origin: Option<(&'a str, &'a str)>,
    conflict: bool,
}

/// Called under a write transaction, including from the normal turn seal.
/// A losing save still becomes a comparable, immutable version.
fn append(db: &Connection, chat: &str, id: &str, edit: Edit<'_>) -> SqlResult<()> {
    let revision = new_id();
    let now = now_rfc3339();
    let (run, destination) = edit.origin.unzip();
    db.execute(
        "INSERT INTO artifact_revisions(chat_id,artifact_id,id,number,format,source,base,kind,created_at,run_id,destination,conflict)
         SELECT ?1,?2,?3,coalesce(max(number),0)+1,?4,?5,?6,?7,?8,?9,?10,?11
         FROM artifact_revisions WHERE chat_id=?1 AND artifact_id=?2",
        params![chat,id,revision,edit.format,edit.source,edit.base,edit.kind,now,run,destination,edit.conflict],
    )?;
    db.execute(
        "UPDATE artifacts SET updated_at=?3, selected=CASE WHEN ?4 THEN selected ELSE ?5 END
         WHERE chat_id=?1 AND id=?2",
        params![chat, id, now, edit.conflict, revision],
    )?;
    Ok(())
}

impl Engine {
    pub fn list_documents(&self, chat: &str) -> Result<Vec<Summary>, String> {
        let db = self.connection()?;
        let mut query = db
            .prepare(&format!(
                "{SUMMARY} ORDER BY a.updated_at DESC,a.rowid DESC"
            ))
            .map_err(|_| DATABASE)?;
        let rows = query
            .query_map([chat], |r| summary(&db, r))
            .map_err(|_| DATABASE)?;
        rows.collect::<SqlResult<_>>().map_err(|_| DATABASE.into())
    }

    pub fn load_document(&self, chat: &str, id: &str) -> Result<Document, String> {
        load(&*self.connection()?, chat, id).map_err(|_| GONE.into())
    }

    fn write_document(
        &self,
        chat: &str,
        id: &str,
        edit: impl FnOnce(&Connection) -> Result<(), String>,
    ) -> Result<Document, String> {
        let mut db = self.connection()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| DATABASE)?;
        edit(&tx)?;
        let doc = load(&tx, chat, id).map_err(|_| DATABASE)?;
        tx.commit().map_err(|_| DATABASE)?;
        Ok(doc)
    }

    pub fn create_document(
        &self,
        chat: &str,
        title: &str,
        format: Format,
        run: Option<&str>,
    ) -> Result<Document, String> {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 100 || title.chars().any(char::is_control) {
            return Err("Enter a title between 1 and 100 characters on a single line.".into());
        }
        let id = new_id();
        self.write_document(chat, &id, |db| {
            let reply = run.map(|run| messages::reply(db, chat, run)).transpose()?;
            let format = format.name();
            let source = reply
                .as_ref()
                .map_or("", |(text, _)| messages::source(text, format));
            validate(source)?;
            db.execute(
                "INSERT INTO artifacts(chat_id,id,title,selected,updated_at)
                 VALUES(?1,?2,?3,'','')",
                [chat, &id, title],
            )
            .map_err(|_| DATABASE)?;
            let edit = Edit {
                format,
                source,
                base: None,
                kind: if run.is_some() { "model" } else { "user" },
                origin: run.zip(reply.as_ref().map(|(_, d)| d.as_str())),
                conflict: false,
            };
            append(db, chat, &id, edit).map_err(|_| DATABASE.into())
        })
    }

    // A proposal might change the selection before the first keystroke is
    // persisted. Keep the older base, so that saving never replaces it silently.
    pub fn save_document_draft(
        &self,
        chat: &str,
        id: &str,
        base: &str,
        source: Option<&str>,
        draft_version: i64,
    ) -> Result<i64, String> {
        if let Some(text) = source {
            validate(text)?;
        }
        self.connection()?.query_row(
            "UPDATE artifacts SET draft=?4,draft_base=CASE WHEN ?4 IS NOT NULL THEN ?3 END,
              draft_version=draft_version+1,updated_at=?6
             WHERE chat_id=?1 AND id=?2 AND draft_version=?5
               AND (draft_base IS NULL OR draft_base=?3)
               AND EXISTS(SELECT 1 FROM artifact_revisions WHERE chat_id=?1 AND artifact_id=?2 AND id=?3)
             RETURNING draft_version",
            params![chat,id,base,source,draft_version,now_rfc3339()],|r|r.get(0),
        ).map_err(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => STALE.into(),
            _ => DATABASE.into(),
        })
    }

    pub fn save_document(
        &self,
        chat: &str,
        id: &str,
        base: &str,
        source: &str,
        draft_version: i64,
    ) -> Result<Document, String> {
        validate(source)?;
        self.write_document(chat, id, |db| {
            let saved = share(db, chat, id, base)?;
            let matches = db
                .execute(
                    "UPDATE artifacts SET draft=NULL,draft_base=NULL,draft_version=draft_version+1
                 WHERE chat_id=?1 AND id=?2 AND draft_version=?5
                 AND (draft IS NULL OR (draft_base=?3 AND draft=?4))",
                    params![chat, id, base, source, draft_version],
                )
                .map_err(|_| DATABASE)?;
            append(
                db,
                chat,
                id,
                Edit {
                    format: &saved.format,
                    source,
                    base: Some(base),
                    kind: "user",
                    origin: None,
                    conflict: saved.selected != base || matches != 1,
                },
            )
            .map_err(|_| DATABASE.into())
        })
    }

    pub fn restore_document(
        &self,
        chat: &str,
        id: &str,
        revision: &str,
        selected: &str,
        draft_version: i64,
    ) -> Result<Document, String> {
        self.write_document(chat, id, |db| {
            let saved = share(db, chat, id, revision)?;
            let version: i64 = db
                .query_row(
                    "SELECT draft_version FROM artifacts WHERE chat_id=?1 AND id=?2",
                    [chat, id],
                    |r| r.get(0),
                )
                .map_err(|_| DATABASE)?;
            if saved.selected != selected || version != draft_version {
                return Err(STALE.into());
            }
            append(
                db,
                chat,
                id,
                Edit {
                    format: &saved.format,
                    source: &saved.source,
                    base: Some(revision),
                    kind: "restore",
                    origin: None,
                    conflict: false,
                },
            )
            .map_err(|_| DATABASE.into())
        })
    }
}
