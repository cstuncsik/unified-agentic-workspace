//! Imported bytes are profile-local. The source handle is mutable, but a
//! published blob, the passages extracted from it and sent references are not.
mod extract;
mod retrieval;
#[cfg(test)]
mod tests;

use super::{Engine, DATABASE};
use crate::util::new_id;
pub(super) use retrieval::context;
use rusqlite::{params, Connection, Result as SqlResult, Row};
use serde::{Deserialize, Serialize};

const STALE: &str = "The file was removed or changed. Reopen the file list and try again.";
const MAX_FILES: usize = 128;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Upload {
    pub chat_id: Option<String>,
    pub project_id: Option<String>,
    pub replace: Option<String>,
    pub name: String,
    pub size: usize,
    pub data: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub lineage: String,
    pub chat_id: Option<String>,
    pub project_id: Option<String>,
    pub name: String,
    pub size: usize,
    pub version: i64,
    pub hash: String,
    pub mime: String,
    pub mode: String,
    pub status: String,
    pub error: Option<String>,
    pub excluded: bool,
    pub excluded_passages: usize,
}

fn source(row: &Row) -> SqlResult<Source> {
    Ok(Source {
        id: row.get("id")?,
        lineage: row.get("lineage")?,
        chat_id: row.get("chat_id")?,
        project_id: row.get("project_id")?,
        name: row.get("name")?,
        size: row.get("size")?,
        version: row.get("version")?,
        hash: row.get("hash")?,
        mime: row.get("mime")?,
        mode: row.get("mode")?,
        status: row.get("status")?,
        error: row.get("error")?,
        excluded: false,
        excluded_passages: 0,
    })
}

pub(super) fn list(
    db: &Connection,
    chat: Option<&str>,
    project: Option<&str>,
) -> SqlResult<Vec<Source>> {
    // Sharing choices belong to the requesting chat, including for files
    // shared by a project. A project settings sheet has no chat selected.
    let mut query = db.prepare(
        "SELECT s.*,
            EXISTS(SELECT 1 FROM exclusions WHERE chat_id=?1
                AND part_id='file/'||s.lineage) AS excluded,
            (SELECT count(*) FROM exclusions WHERE chat_id=?1
                AND part_id GLOB 'passage/'||s.lineage||'/*') AS excluded_passages
         FROM file_sources s WHERE s.chat_id=?1 OR s.project_id=?2 ORDER BY s.rowid",
    )?;
    let rows = query.query_map(params![chat, project], |row| {
        let mut file = source(row)?;
        file.excluded = row.get("excluded")?;
        file.excluded_passages = row.get("excluded_passages")?;
        Ok(file)
    })?;
    rows.collect()
}

impl Engine {
    pub fn import_file(&self, input: Upload) -> Result<Source, String> {
        // Commit the revocation *before* decoding any replacement, even a
        // malformed one. No database or provider lock is held by a parser.
        let mut current = begin(&*self.connection()?, &input)?;
        // The picker serializes its batch. Bound concurrent IPC calls here
        // too, without queuing large uploads or delaying revocation.
        let permit = self.file_permits.try_acquire();
        let result = if permit.is_ok() {
            extract::process(&mut current, input.data)
        } else {
            Err("Two files are processing. Replace this file when they finish.")
        };
        let mut db = self.connection()?;
        match publish(&mut db, &current, result) {
            // A failed index write rolls back its entire transaction. Keep a
            // visible failure if the profile can still store that update.
            Err(error) if error == DATABASE => publish(
                &mut db,
                &current,
                Err("Could not store this file. Check disk space and replace it."),
            ),
            outcome => outcome,
        }
    }

    pub fn remove_file(&self, id: &str) -> Result<(), String> {
        match self
            .connection()?
            .execute("DELETE FROM file_sources WHERE id=?1", [id])
        {
            Ok(1) => Ok(()),
            Ok(_) => Err(STALE.into()),
            Err(_) => Err(DATABASE.into()),
        }
    }
}

fn begin(db: &Connection, input: &Upload) -> Result<Source, String> {
    if input.chat_id.is_some() == input.project_id.is_some() {
        return Err("Choose a chat or a project for this file.".into());
    }
    let id = input.replace.clone().unwrap_or_else(new_id);
    let name = extract::display_name(&input.name);
    let (mime, mode) = extract::classify(&name, input.size);
    let size = i64::try_from(input.size).unwrap_or(i64::MAX);
    let args = params![id, input.chat_id, input.project_id, name, size, mime, mode];
    let result = if input.replace.is_some() {
        db.query_row(
            "UPDATE file_sources SET name=?4,size=?5,mime=?6,mode=?7,version=version+1,
               hash='',status='processing',error=NULL,blob_id=NULL
             WHERE id=?1 AND chat_id IS ?2 AND project_id IS ?3 RETURNING *",
            args,
            source,
        )
    } else {
        let count: usize = db
            .query_row(
                "SELECT count(*) FROM file_sources WHERE chat_id=?1 OR project_id=?2",
                params![input.chat_id, input.project_id],
                |r| r.get(0),
            )
            .map_err(|_| DATABASE)?;
        if count >= MAX_FILES {
            return Err(format!(
                "Remove a file first. Each chat or project can hold {MAX_FILES} files."
            ));
        }
        db.query_row(
            "INSERT INTO file_sources
                (id,lineage,chat_id,project_id,name,size,mime,mode,version,hash,status)
             VALUES(?1,?1,?2,?3,?4,?5,?6,?7,1,'','processing') RETURNING *",
            args,
            source,
        )
    };
    result.map_err(|_| STALE.into())
}

// A slow import may finish after another replacement, deletion or project
// removal. Never publish into a different generation, even on failure.
fn publish(
    db: &mut Connection,
    current: &Source,
    result: Result<extract::Document, &'static str>,
) -> Result<Source, String> {
    let tx = db.transaction().map_err(|_| DATABASE)?;
    let live: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM file_sources
         WHERE id=?1 AND version=?2 AND status='processing')",
            params![current.id, current.version],
            |r| r.get(0),
        )
        .map_err(|_| DATABASE)?;
    if !live {
        return Err(STALE.into());
    }
    let (blob, status, error) = match result {
        Ok(document) => {
            tx.execute(
                "INSERT INTO file_blobs(content,hash) VALUES(?1,?2)",
                params![document.bytes, current.hash],
            )
            .map_err(|_| DATABASE)?;
            let blob = tx.last_insert_rowid();
            let mut insert = tx
                .prepare("INSERT INTO file_passages(blob_id,location,body) VALUES(?1,?2,?3)")
                .map_err(|_| DATABASE)?;
            for (location, body) in document.passages {
                insert
                    .execute(params![blob, location, body])
                    .map_err(|_| DATABASE)?;
            }
            (Some(blob), "ready", None)
        }
        Err(problem) => (None, "failed", Some(problem)),
    };
    let saved = tx
        .query_row(
            "UPDATE file_sources SET hash=?3,blob_id=?4,status=?5,error=?6,mime=?7,mode=?8
             WHERE id=?1 AND version=?2 AND status='processing' RETURNING *",
            params![
                current.id,
                current.version,
                current.hash,
                blob,
                status,
                error,
                current.mime,
                current.mode,
            ],
            source,
        )
        .map_err(|_| DATABASE)?;
    tx.commit().map_err(|_| DATABASE)?;
    Ok(saved)
}

pub(super) fn recover(db: &Connection) -> SqlResult<()> {
    db.execute(
        "UPDATE file_sources SET status='failed',error='Import interrupted. Replace this file to try again.'
         WHERE status='processing'", [],
    )?;
    Ok(())
}

pub(super) fn record(db: &Connection, run: &str, ids: &[&str]) -> SqlResult<()> {
    let mut insert = db.prepare(
        "INSERT INTO file_refs(chat_id,run_id,lineage,version,name,blob_id)
         SELECT s.chat_id,?1,s.lineage,s.version,s.name,s.blob_id
         FROM file_sources s JOIN runs r ON r.conversation_id=s.chat_id
         WHERE r.id=?1 AND s.id=?2 AND s.status='ready'
         ON CONFLICT DO NOTHING",
    )?;
    for id in ids {
        insert.execute([run, id])?;
    }
    Ok(())
}

pub(super) fn fork(db: &Connection, parent: &str, child: &str, runs: &[&str]) -> SqlResult<()> {
    let mut copy = db.prepare(
        "INSERT INTO file_refs(chat_id,run_id,lineage,version,name,blob_id)
         SELECT ?2,run_id,lineage,version,name,blob_id FROM file_refs
         WHERE chat_id=?1 AND run_id=?3",
    )?;
    for run in runs {
        copy.execute([parent, child, run])?;
    }

    // Only a still-active version included in this exact prefix is eligible.
    // Historical references alone cannot reactivate a removed/replaced file.
    let sources = db
        .prepare(
            "SELECT s.id FROM file_sources s WHERE s.chat_id=?1 AND EXISTS (
            SELECT 1 FROM file_refs r WHERE r.chat_id=?2 AND r.lineage=s.lineage
            AND r.blob_id=s.blob_id AND r.version=s.version) ORDER BY s.rowid",
        )?
        .query_map([parent, child], |r| r.get::<_, String>(0))?
        .collect::<SqlResult<Vec<_>>>()?;
    let mut attach = db.prepare(
        "INSERT INTO file_sources(id,lineage,chat_id,name,size,version,hash,mime,mode,status,blob_id)
         SELECT ?1,lineage,?2,name,size,version,hash,mime,mode,status,blob_id
         FROM file_sources WHERE id=?3",
    )?;
    for id in sources {
        attach.execute(params![new_id(), child, id])?;
    }
    Ok(())
}
