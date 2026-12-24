//! History mutations are local. They never acquire credentials or dispatch a run.
use super::{artifacts, files, store, Draft, Engine, Turn, Usage, DATABASE};
use crate::util::{new_id, now_rfc3339};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ChatChange {
    Rename { title: String },
    Star { value: bool },
    Archive { value: bool },
    Expand { value: bool },
    Delete,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub(super) id: String,
    pub(super) run_id: Option<String>,
    pub(super) snippet: String,
}

pub(super) fn title(prompt: &str) -> String {
    prompt
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(80)
        .collect()
}

fn changed(result: rusqlite::Result<usize>) -> Result<(), String> {
    match result {
        Ok(1) => Ok(()),
        Ok(_) => Err("This chat no longer exists.".into()),
        Err(_) => Err(DATABASE.into()),
    }
}

impl Engine {
    pub fn select_chat(&self, id: Option<&str>) -> Result<(), String> {
        let mut db = self.connection()?;
        let tx = db.transaction().map_err(|_| DATABASE)?;
        changed(tx.execute("UPDATE local_profile SET selected_chat=?1", [id]))?;
        // Reveal only on explicit navigation. Reopening a profile must keep
        // the saved expansion state, even for a selected, hidden descendant.
        if let Some(id) = id {
            tx.execute(
                "WITH RECURSIVE ancestors(id) AS (
                     SELECT parent_id FROM conversations WHERE id=?1
                     UNION ALL
                     SELECT c.parent_id FROM conversations c JOIN ancestors a ON c.id=a.id
                 )
                 UPDATE conversations SET expanded=1
                 WHERE id IN (SELECT id FROM ancestors) AND expanded=0 AND archived=0",
                [id],
            )
            .map_err(|_| DATABASE)?;
        }
        tx.commit().map_err(|_| DATABASE.into())
    }

    pub fn new_draft(&self) -> Result<Draft, String> {
        self.connection()?
            .query_row(
                "SELECT new_draft,new_draft_selection,0 FROM local_profile",
                [],
                store::draft,
            )
            .map_err(|_| DATABASE.into())
    }

    pub fn save_draft(&self, id: Option<&str>, draft: &Draft) -> Result<(), String> {
        let db = self.connection()?;
        let selection = if draft.text.is_empty() {
            ""
        } else {
            &draft.selection
        };
        changed(match id {
            Some(id) => db.execute(
                "UPDATE conversations SET draft=?2,draft_selection=?3,review_draft=?4 WHERE id=?1",
                params![
                    id,
                    draft.text,
                    selection,
                    draft.review && !draft.text.is_empty()
                ],
            ),
            None => db.execute(
                "UPDATE local_profile SET new_draft=?1,new_draft_selection=?2",
                params![draft.text, selection],
            ),
        })
    }

    pub fn update_chat(&self, id: &str, change: ChatChange) -> Result<(), String> {
        let mut db = self.connection()?;
        changed(match change {
            ChatChange::Rename { title } => {
                let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
                if title.is_empty() || title.chars().count() > 120 {
                    return Err("Enter a title between 1 and 120 characters.".into());
                }
                db.execute(
                    "UPDATE conversations SET title=?2,manual_title=1 WHERE id=?1",
                    params![id, title],
                )
            }
            ChatChange::Star { value } => db.execute(
                "UPDATE conversations SET starred=?2 WHERE id=?1",
                params![id, value],
            ),
            ChatChange::Archive { value } => db.execute(
                "UPDATE conversations SET archived=?2 WHERE id=?1",
                params![id, value],
            ),
            ChatChange::Expand { value } => db.execute(
                "UPDATE conversations SET expanded=?2 WHERE id=?1",
                params![id, value],
            ),
            ChatChange::Delete => {
                // Removing navigation links never removes independent work.
                // The deferred head FK lets us delete just this chat's runs.
                let tx = db.transaction().map_err(|_| DATABASE)?;
                let busy: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM runs WHERE conversation_id=?1 AND (status IN ('pending','streaming') OR occurrence IN (SELECT id FROM occurrences WHERE finished IS NULL)))",
                    [id], |r| r.get(0),
                ).map_err(|_| DATABASE)?;
                if busy {
                    return Err("Stop the response in this chat before deleting it.".into());
                }
                tx.execute(
                    "DELETE FROM run_events WHERE run_id IN (SELECT id FROM runs WHERE conversation_id=?1)",
                    [id],
                ).map_err(|_| DATABASE)?;
                tx.execute(
                    "DELETE FROM message_parts WHERE run_id IN (SELECT id FROM runs WHERE conversation_id=?1)",
                    [id],
                ).map_err(|_| DATABASE)?;
                tx.execute("DELETE FROM runs WHERE conversation_id=?1", [id])
                    .map_err(|_| DATABASE)?;
                changed(tx.execute("DELETE FROM conversations WHERE id=?1", [id]))?;
                return tx.commit().map_err(|_| DATABASE.into());
            }
        })
    }

    pub fn branch_chat(&self, id: &str, point: Option<&str>) -> Result<String, String> {
        let mut db = self.connection()?;
        let tx = db.transaction().map_err(|_| DATABASE)?;
        let source: String = tx
            .query_row("SELECT title FROM conversations WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .map_err(|_| "Reopen the parent chat before branching.")?;
        let child = new_id();
        let (relation, title) = if point.is_some() {
            ("fork", title(&format!("Fork of {source}")))
        } else {
            ("child", "New chat".into())
        };
        tx.execute(
            "INSERT INTO conversations(id,parent_id,relation,fork_point,title,updated_at,project_id,temporary,checkout_id)
             SELECT ?1,?2,?3,?4,?5,?6,project_id,temporary,checkout_id FROM conversations WHERE id=?2",
            params![child, id, relation, point, title, now_rfc3339()],
        )
        .map_err(|_| DATABASE)?;
        if let Some(point) = point {
            let mut source = store::load(&tx, id).map_err(|_| DATABASE)?;
            let invalid = "Choose a visible message or a finished response to fork.";
            let (run, role) = point.split_once('/').ok_or(invalid)?;
            let end = source
                .turns
                .iter()
                .position(|t| t.run_id == run)
                .ok_or(invalid)?;
            let last = &mut source.turns[end];
            match role {
                "user" => {
                    last.prompt_only = true;
                    last.text.clear();
                    last.calls.clear();
                    last.reply_excluded = false;
                    last.status = "completed".into();
                    last.error = None;
                    last.usage = Usage::default();
                }
                "assistant" => {
                    if last.text.is_empty()
                        || matches!(last.status.as_str(), "pending" | "streaming")
                    {
                        return Err(invalid.into());
                    }
                }
                _ => return Err(invalid.into()),
            }
            let prefix = &source.turns[..=end];
            snapshot(&tx, &child, prefix).map_err(|_| DATABASE)?;
            artifacts::fork(&tx, id, &child, prefix).map_err(|_| DATABASE)?;
            let runs: Vec<_> = prefix.iter().map(|t| t.run_id.as_str()).collect();
            files::fork(&tx, id, &child, &runs).map_err(|_| DATABASE)?;
            tx.execute(
                "INSERT INTO exclusions(chat_id,part_id) SELECT ?2,part_id FROM exclusions WHERE chat_id=?1",
                [id,&child],
            ).map_err(|_| DATABASE)?;
        }
        tx.commit().map_err(|_| DATABASE)?;
        Ok(child)
    }

    pub fn search_chats(&self, query: &str) -> Result<Vec<SearchHit>, String> {
        let term = query.trim().to_lowercase();
        if term.is_empty() {
            return Ok(vec![]);
        }
        search(&*self.connection()?, &term).map_err(|_| DATABASE.into())
    }
}

fn snapshot(db: &Connection, id: &str, turns: &[Turn]) -> rusqlite::Result<()> {
    let mut insert = db.prepare(
        "INSERT INTO fork_turns(conversation_id,position,source_run,destination,
            prompt,reply,status,error,usage,prompt_only,prompt_excluded,reply_excluded,sources,calls)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
    )?;
    for (position, t) in turns.iter().enumerate() {
        insert.execute(params![
            id,
            position,
            t.run_id,
            store::json(&t.destination)?,
            t.prompt,
            t.text,
            t.status,
            t.error,
            store::json(&t.usage)?,
            t.prompt_only,
            t.prompt_excluded,
            t.reply_excluded,
            store::json(&t.sources)?,
            store::json(&t.calls)?,
        ])?;
    }
    Ok(())
}

// Search literal text (including punctuation), case-insensitively beyond
// SQLite's ASCII LIKE. Return one excerpt per chat, with a title match first.
// Neither draft text nor provider metadata are searchable.
fn search(db: &Connection, term: &str) -> rusqlite::Result<Vec<SearchHit>> {
    let mut hits = HashMap::new();
    let mut stmt = db.prepare(
        "SELECT id,NULL,title FROM conversations
         UNION ALL
         SELECT r.conversation_id,r.id,m.body FROM message_parts m JOIN runs r ON m.run_id=r.id
         UNION ALL
         SELECT conversation_id,source_run,prompt FROM fork_turns
         UNION ALL
         SELECT conversation_id,source_run,reply FROM fork_turns",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        if hits.contains_key(&id) {
            continue;
        }
        let body: String = row.get(2)?;
        let folded = body.to_lowercase();
        if let Some(at) = folded.find(term) {
            let start = folded[..at].chars().count().saturating_sub(30);
            let snippet: String = body.chars().skip(start).take(110).collect();
            hits.insert(
                id.clone(),
                SearchHit {
                    id,
                    run_id: row.get(1)?,
                    snippet: snippet.split_whitespace().collect::<Vec<_>>().join(" "),
                },
            );
        }
    }
    let mut order =
        db.prepare("SELECT id FROM conversations ORDER BY updated_at DESC,rowid DESC")?;
    let mut rows = order.query([])?;
    let mut results = Vec::with_capacity(hits.len());
    while let Some(row) = rows.next()? {
        if let Some(hit) = hits.remove(&row.get::<_, String>(0)?) {
            results.push(hit);
        }
    }
    Ok(results)
}
