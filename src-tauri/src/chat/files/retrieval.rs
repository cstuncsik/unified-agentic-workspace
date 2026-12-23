//! Local lexical retrieval. Only the current chat and its live membership
//! can grant access. In particular, file_refs is never a source for search.
use super::{extract, list, Source};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use rusqlite::{params, Connection, Result};

pub(crate) struct Excerpt {
    pub source: Source,
    pub location: String,
    pub content: String,
    pub image: Option<String>,
    pub image_bytes: usize,
    pub issue: Option<String>,
}

impl Excerpt {
    fn issue(source: Source, message: &str) -> Self {
        Self {
            source,
            location: String::new(),
            content: String::new(),
            image: None,
            image_bytes: 0,
            issue: Some(message.into()),
        }
    }
}

// Only quoted words reach MATCH. Never interpret user text as FTS operators.
// Keep the expression bounded even for a pasted long prompt.
fn keywords(prompt: &str) -> String {
    const STOP: &[&str] = &[
        "a", "i", "an", "and", "are", "as", "at", "be", "by", "can", "could", "did", "do", "does",
        "for", "from", "give", "has", "how", "in", "is", "it", "me", "my", "of", "on", "or",
        "please", "show", "tell", "that", "the", "their", "this", "to", "us", "was", "we", "what",
        "when", "where", "which", "who", "why", "will", "with", "would", "you", "your",
    ];
    let mut terms = Vec::new();
    for word in prompt.split(|c: char| !c.is_alphanumeric()) {
        if word.is_empty() || word.len() > 64 {
            continue;
        }
        let word = word.to_lowercase();
        if !STOP.contains(&word.as_str()) {
            let quoted = format!("\"{word}\"");
            if !terms.contains(&quoted) {
                terms.push(quoted);
                if terms.len() == 24 {
                    break;
                }
            }
        }
    }
    terms.join(" OR ")
}

fn search(db: &Connection, id: &str, query: &str) -> Result<Vec<(String, String)>> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    // A document's chunks are inserted in one transaction. Drive FTS5
    // with that rowid range instead of scanning every matching document
    // once per file. The join still requires an exact live blob match.
    let mut stmt = db.prepare_cached(
        "SELECT p.location,p.body FROM file_sources s
         CROSS JOIN file_index
         CROSS JOIN file_passages p ON p.id=file_index.rowid AND p.blob_id=s.blob_id
         WHERE s.id=?1 AND s.status='ready' AND file_index MATCH ?2
           AND file_index.rowid BETWEEN (SELECT min(id) FROM file_passages WHERE blob_id=s.blob_id)
                                    AND (SELECT max(id) FROM file_passages WHERE blob_id=s.blob_id)
         ORDER BY rank,p.id LIMIT 4",
    )?;
    let rows = stmt.query_map([id, query], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

fn direct(db: &Connection, source: Source) -> Result<Excerpt> {
    let bytes: Vec<u8> = db.query_row(
        "SELECT b.content FROM file_sources s JOIN file_blobs b ON b.id=s.blob_id
         WHERE s.id=?1 AND s.version=?2 AND s.status='ready'",
        params![source.id, source.version],
        |r| r.get(0),
    )?;
    let size = bytes.len();
    let (location, content, image) = if source.mime.starts_with("image/") {
        let url = format!("data:{};base64,{}", source.mime, STANDARD.encode(bytes));
        ("Image".into(), String::new(), Some(url))
    } else {
        let text = String::from_utf8(bytes).map_err(|_| rusqlite::Error::InvalidQuery)?;
        (extract::lines(1, &text), text, None)
    };
    Ok(Excerpt {
        source,
        location,
        content,
        image_bytes: if image.is_some() { size } else { 0 },
        image,
        issue: None,
    })
}

pub(in crate::chat) fn context(
    db: &Connection,
    chat: &str,
    project: Option<&str>,
    prompt: &str,
) -> Result<Vec<Excerpt>> {
    let member: bool = db.query_row(
        "SELECT project_id IS ?2 FROM conversations WHERE id=?1",
        params![chat, project],
        |r| r.get(0),
    )?;
    if !member {
        return Err(rusqlite::Error::QueryReturnedNoRows);
    }
    let query = keywords(prompt);
    let mut excerpts = Vec::new();
    // Bound the preview separately from the stricter wire budget. Return a
    // visible issue for every over-budget source, never a truncated file.
    let mut text_left = 512 * 1024;
    let mut images_left = 2 * extract::MAX_BYTES;
    const LIMIT: &str = "Too much file context to preview. Remove files or use smaller ones.";
    for source in list(db, Some(chat), project)? {
        if source.excluded {
            // Preserve the label for review without reading the blob or
            // charging any preview budget. Fail closed if sent unfiltered.
            excerpts.push(Excerpt::issue(source, "This file is excluded."));
        } else if source.status != "ready" {
            let reason = source
                .error
                .clone()
                .unwrap_or_else(|| "This file is still processing.".into());
            excerpts.push(Excerpt::issue(source, &reason));
        } else if source.mode == "search" {
            let matches = search(db, &source.id, &query)?;
            let size = matches.iter().map(|(_, text)| text.len()).sum::<usize>();
            if matches.is_empty() {
                excerpts.push(Excerpt::issue(
                    source,
                    "No matching passages. Add specific terms to your message.",
                ));
            } else if size > text_left {
                excerpts.push(Excerpt::issue(source, LIMIT));
            } else {
                text_left -= size;
                for (location, content) in matches {
                    excerpts.push(Excerpt {
                        source: source.clone(),
                        location,
                        content,
                        image: None,
                        image_bytes: 0,
                        issue: None,
                    });
                }
            }
        } else if source.mime.starts_with("image/") && images_left == 0 {
            excerpts.push(Excerpt::issue(source, LIMIT));
        } else {
            let excerpt = direct(db, source)?;
            let images = excerpt.image_bytes;
            if images > images_left || excerpt.content.len() > text_left {
                if images > images_left {
                    images_left = 0;
                }
                excerpts.push(Excerpt::issue(excerpt.source, LIMIT));
            } else {
                images_left -= images;
                text_left -= excerpt.content.len();
                excerpts.push(excerpt);
            }
        }
    }
    Ok(excerpts)
}
