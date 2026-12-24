use super::{append, validate, Edit};
use crate::chat::{store, Turn};
use rusqlite::{Connection, Result as SqlResult};

pub(super) fn reply(db: &Connection, chat: &str, run: &str) -> Result<(String, String), String> {
    // Only a reply on the current, visible branch can become a document.
    // Inherited replies come from the local snapshot, never the parent.
    let error = "Choose a completed reply in the current chat.";
    let turn = store::load(db, chat)
        .map_err(|_| error)?
        .turns
        .into_iter()
        .find(|t| {
            t.run_id == run && t.status == "completed" && !t.prompt_only && !t.text.is_empty()
        })
        .ok_or(error)?;
    let destination = store::json(&turn.destination).map_err(|_| error)?;
    Ok((turn.text, destination))
}

/// Keep source bytes intact between complete fences, including CRLF and
/// trailing whitespace. A Markdown document can contain its own code samples.
pub(super) fn source<'a>(text: &'a str, format: &str) -> &'a str {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let before = offset;
        offset += line.len();
        let start = line.trim_start();
        let Some(marker @ ('`' | '~')) = start.chars().next() else {
            continue;
        };
        let width = start.chars().take_while(|c| *c == marker).count();
        if width < 3 {
            continue;
        }
        if format == "markdown"
            && (!matches!(start[width..].trim(), "md" | "markdown" | "")
                || !text[..before].trim().is_empty())
        {
            return text;
        }
        let mut end = offset;
        for inner in text[offset..].split_inclusive('\n') {
            let close = inner.trim();
            if close.len() >= width && close.chars().all(|c| c == marker) {
                if format == "markdown" && !text[end + inner.len()..].trim().is_empty() {
                    return text;
                }
                return &text[offset..end];
            }
            end += inner.len();
        }
        break;
    }
    text
}

pub(in crate::chat) fn generated(db: &Connection, chat: &str, run: &str) -> SqlResult<bool> {
    db.prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM artifact_revisions WHERE chat_id=?1 AND run_id=?2)",
    )?
    .query_row([chat, run], |r| r.get(0))
}

pub(in crate::chat) fn propose(
    db: &Connection,
    run: &str,
    artifact: &str,
    base: &str,
    text: &str,
) -> SqlResult<()> {
    let (chat, destination, format, conflict): (String, String, String, bool) = db.query_row(
        "SELECT r.conversation_id,r.destination,v.format,(a.selected<>v.id OR a.draft IS NOT NULL)
         FROM runs r JOIN artifacts a ON a.chat_id=r.conversation_id
         JOIN artifact_revisions v ON v.chat_id=a.chat_id AND v.artifact_id=a.id
         WHERE r.id=?1 AND r.status='completed' AND a.id=?2 AND v.id=?3",
        [run, artifact, base],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let source = source(text, &format);
    // A response over the editor limit remains available in the transcript.
    // It must never roll back completion or silently truncate the proposal.
    if source.trim().is_empty() || validate(source).is_err() {
        return Ok(());
    }
    append(
        db,
        &chat,
        artifact,
        Edit {
            format: &format,
            source,
            base: Some(base),
            kind: "model",
            origin: Some((run, &destination)),
            conflict,
        },
    )
}

/// A user message references the version sent. A corresponding response
/// can also pin its own generated revision. Repeating this in transcript
/// order leaves the last visible reference selected, independent of edits,
/// later turns, alternative responses and unsaved work in the parent.
pub(in crate::chat) fn fork(
    db: &Connection,
    parent: &str,
    child: &str,
    turns: &[Turn],
) -> SqlResult<()> {
    let mut select = db.prepare(
        "INSERT INTO artifacts(chat_id,id,title,selected,updated_at)
         SELECT ?2,a.id,a.title,r.id,r.created_at FROM artifacts a
         JOIN artifact_revisions r ON r.chat_id=a.chat_id AND r.artifact_id=a.id
         WHERE a.chat_id=?1 AND a.id=?3 AND r.id=?4
         ON CONFLICT(chat_id,id) DO UPDATE SET selected=excluded.selected,updated_at=excluded.updated_at",
    )?;
    let mut copy = db.prepare(
        "INSERT INTO artifact_revisions(chat_id,artifact_id,id,number,format,source,base,kind,created_at,run_id,destination,conflict)
         SELECT ?2,artifact_id,id,number,format,source,base,kind,created_at,run_id,destination,conflict
         FROM artifact_revisions WHERE chat_id=?1 AND artifact_id=?3 AND id=?4
         ON CONFLICT(chat_id,artifact_id,id) DO NOTHING",
    )?;
    let mut pin = |artifact: &str, revision: &str| -> SqlResult<()> {
        if select.execute([parent, child, artifact, revision])? != 1 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        copy.execute([parent, child, artifact, revision])?;
        Ok(())
    };
    let mut generated = db.prepare(
        "SELECT artifact_id,id FROM artifact_revisions WHERE chat_id=?1 AND run_id=?2 ORDER BY number",
    )?;
    for turn in turns {
        for reference in &turn.sources {
            if let Some((artifact, revision)) = reference.revision() {
                pin(artifact, revision)?;
            }
        }
        if !turn.prompt_only {
            let mut links = generated.query([parent, &turn.run_id])?;
            while let Some(row) = links.next()? {
                pin(&row.get::<_, String>(0)?, &row.get::<_, String>(1)?)?;
            }
        }
    }
    Ok(())
}
