//! Only an explicit GitHub connection enables polling. Associations outlast
//! branches. Network and credential operations happen outside SQLite locks.
mod api;
#[cfg(test)]
mod tests;

use crate::{accounts, checkouts, engine::Engine, util::now_rfc3339};
use api::{Api, Branch};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::MutexGuard};
use tauri::State;

const DATABASE: &str = "Couldn’t access GitHub settings. Check local storage.";
const STALE: &str =
    "The GitHub connection, checkout or pull request changed. Refresh to try again.";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct Target {
    repository: String,
    number: i64,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
struct Detail {
    label: String,
    updated: String,
}
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Pull {
    #[serde(flatten)]
    target: Target,
    title: String,
    state: String,
    head: String,
    updated: String,
    checks: Option<Detail>,
    reviews: Option<Detail>,
}
#[derive(Deserialize, Copy, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    Pull,
    Checks,
    Reviews,
}
#[derive(Serialize, Default)]
pub struct Status {
    login: Option<String>,
    pulls: HashMap<String, Pull>,
}

fn db(engine: &Engine) -> Result<MutexGuard<'_, Connection>, String> {
    engine.db.lock().map_err(|_| DATABASE.into())
}
fn origin(_engine: &Engine) -> String {
    #[cfg(debug_assertions)]
    if _engine.profile().is_isolated() {
        // An isolated test profile must never fall back to the live service.
        let port = std::env::var("UAW_TEST_GITHUB_PORT")
            .unwrap_or_default()
            .parse::<u16>()
            .unwrap_or_default();
        return format!("http://127.0.0.1:{port}");
    }
    "https://api.github.com".into()
}
fn key_ref(db: &Connection) -> Result<Option<String>, String> {
    db.query_row("SELECT key_ref FROM github_connection", [], |r| r.get(0))
        .optional()
        .map_err(|_| DATABASE.into())
}
fn save(engine: &Engine, account: Option<(&str, &str)>) -> Result<(), String> {
    let _guard = engine.accounts_lock.lock().map_err(|_| DATABASE)?;
    let previous = key_ref(&*db(engine)?)?;
    accounts::replace_key(
        engine.profile().keystore().as_ref(),
        previous.as_deref(),
        account.map(|(_, token)| token),
        true,
        |fresh| {
            let mut conn = db(engine)?;
            let tx = conn.transaction().map_err(|_| DATABASE)?;
            tx.execute("DELETE FROM github_connection", [])
                .map_err(|_| DATABASE)?;
            // Keep the stable PR keys, never reuse private cached data across logins.
            tx.execute("UPDATE github_pulls SET summary=NULL", [])
                .map_err(|_| DATABASE)?;
            if let (Some((login, _)), Some(key)) = (account, fresh) {
                tx.execute(
                    "INSERT INTO github_connection(id,login,key_ref) VALUES(1,?1,?2)",
                    params![login, key],
                )
                .map_err(|_| DATABASE)?;
            }
            tx.commit().map_err(|_| DATABASE.into())
        },
    )
}

#[tauri::command]
pub async fn connect_github(engine: State<'_, Engine>, token: String) -> Result<String, String> {
    let api = Api::new(origin(&engine), token)?;
    let login = api.login().await?;
    save(&engine, Some((&login, &api.token)))?;
    Ok(login)
}
#[tauri::command]
pub async fn disconnect_github(engine: State<'_, Engine>) -> Result<(), String> {
    save(&engine, None)
}

fn status(conn: &Connection) -> Result<Status, String> {
    let mut status = Status {
        login: conn
            .query_row("SELECT login FROM github_connection", [], |r| r.get(0))
            .optional()
            .map_err(|_| DATABASE)?,
        ..Status::default()
    };
    if status.login.is_some() {
        let mut q = conn.prepare(
            "SELECT chat,summary FROM github_links JOIN github_pulls USING(host,repository,number)
             WHERE summary IS NOT NULL"
        ).map_err(|_| DATABASE)?;
        let rows = q
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|_| DATABASE)?;
        for r in rows {
            let (chat, summary) = r.map_err(|_| DATABASE)?;
            status
                .pulls
                .insert(chat, serde_json::from_str(&summary).map_err(|_| DATABASE)?);
        }
    }
    Ok(status)
}
#[tauri::command]
pub async fn github_status(engine: State<'_, Engine>) -> Result<Status, String> {
    status(&*db(&engine)?)
}

fn linked(conn: &Connection, chat: &str) -> Result<Option<Target>, String> {
    let link = conn
        .query_row(
            "SELECT repository, number FROM github_links WHERE chat=?1 AND host='github.com'",
            [chat],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| DATABASE)?;
    link.map(|(repo, n)| Target::new(repo, n)).transpose()
}
fn cached(conn: &Connection, target: &Target) -> Result<Option<Pull>, String> {
    let raw: Option<String> = conn.query_row(
        "SELECT summary FROM github_pulls WHERE host='github.com' AND repository=?1 AND number=?2
         AND summary IS NOT NULL",
        params![target.repository,target.number], |r| r.get(0)
    ).optional().map_err(|_| DATABASE)?;
    let cached = raw
        .map(|s| serde_json::from_str::<Pull>(&s))
        .transpose()
        .map_err(|_| DATABASE)?;
    if cached
        .as_ref()
        .is_some_and(|p| &p.target != target || !api::valid_sha(&p.head))
    {
        return Err(DATABASE.into());
    }
    Ok(cached)
}

struct Request {
    chat: String,
    key_ref: String,
    checkout: checkouts::Checkout,
    link: Option<Target>,
    previous: Option<Pull>,
}
impl Request {
    fn prepare(conn: &Connection, chat: String, checkout_id: &str) -> Result<Self, String> {
        let checkout = checkouts::selected(conn, &chat)?
            .filter(|c| c.id == checkout_id)
            .ok_or(STALE)?;
        let key_ref = key_ref(conn)?.ok_or("Connect GitHub in Settings.")?;
        let link = linked(conn, &chat)?;
        let previous = link
            .as_ref()
            .map(|target| cached(conn, target))
            .transpose()?
            .flatten();
        Ok(Self {
            chat,
            key_ref,
            checkout,
            link,
            previous,
        })
    }

    fn commit(&self, conn: &mut Connection, mut pull: Pull, part: Part) -> Result<Pull, String> {
        let tx = conn.transaction().map_err(|_| DATABASE)?;
        if key_ref(&tx)?.as_ref() != Some(&self.key_ref)
            || linked(&tx, &self.chat)? != self.link
            || checkouts::selected(&tx, &self.chat)?.as_ref() != Some(&self.checkout)
        {
            return Err(STALE.into());
        }
        // Compare the PR and head again. Independent check and review responses
        // must not overwrite a newly selected PR or a newer commit.
        let latest = cached(&tx, &pull.target)?;
        if self.link.as_ref() == Some(&pull.target)
            && latest.as_ref().map(|p| &p.updated) != self.previous.as_ref().map(|p| &p.updated)
        {
            return Err(STALE.into());
        }
        if let Some(mut current) = latest.filter(|p| p.head == pull.head) {
            match part {
                Part::Pull => {
                    pull.checks = current.checks;
                    pull.reviews = current.reviews;
                }
                Part::Checks => {
                    current.checks = pull.checks;
                    pull = current;
                }
                Part::Reviews => {
                    current.reviews = pull.reviews;
                    pull = current;
                }
            }
        } else if !matches!(part, Part::Pull) {
            return Err(STALE.into());
        }
        if self.link.as_ref() != Some(&pull.target) {
            tx.execute("DELETE FROM github_links WHERE chat=?1", [&self.chat])
                .map_err(|_| DATABASE)?;
        }
        let summary = serde_json::to_string(&pull).map_err(|_| DATABASE)?;
        tx.execute(
            "INSERT INTO github_pulls(host,repository,number,summary)
            VALUES('github.com',?1,?2,?3) ON CONFLICT(host,repository,number)
            DO UPDATE SET summary=excluded.summary",
            params![pull.target.repository, pull.target.number, summary],
        )
        .map_err(|_| DATABASE)?;
        if self.link.as_ref() != Some(&pull.target) {
            tx.execute(
                "INSERT INTO github_links(chat,host,repository,number) VALUES(?1,'github.com',?2,?3)",
                params![self.chat,pull.target.repository,pull.target.number],
            ).map_err(|_|DATABASE)?;
        }
        tx.commit().map_err(|_| DATABASE)?;
        Ok(pull)
    }
}

async fn refresh(
    engine: &Engine,
    origin: String,
    chat: String,
    checkout_id: &str,
    part: Part,
    manual: Option<Target>,
) -> Result<Pull, String> {
    let request = Request::prepare(&*db(engine)?, chat, checkout_id)?;
    let token = accounts::read_key(engine.profile().keystore().as_ref(), &request.key_ref)?;
    let api = Api::new(origin, token)?;
    let result = match part {
        Part::Pull => {
            if let Some(target) = manual.or_else(|| request.link.clone()) {
                api.details(target).await?
            } else {
                let branch = read_branch(request.checkout.clone()).await?;
                if key_ref(&*db(engine)?)?.as_ref() != Some(&request.key_ref) {
                    return Err(STALE.into());
                }
                let pull = api.discover(&branch).await?;
                if read_branch(request.checkout.clone()).await? != branch {
                    return Err(STALE.into());
                }
                pull
            }
        }
        Part::Reviews | Part::Checks => {
            let mut previous = request.previous.clone().ok_or(STALE)?;
            let label = api.summary(part, &previous).await?;
            let detail = Some(Detail {
                label,
                updated: now_rfc3339(),
            });
            match part {
                Part::Reviews => previous.reviews = detail,
                _ => previous.checks = detail,
            }
            previous
        }
    };
    request.commit(&mut *db(engine)?, result, part)
}
async fn read_branch(checkout: checkouts::Checkout) -> Result<Branch, String> {
    tokio::task::spawn_blocking(move || Branch::read(&checkout))
        .await
        .map_err(|_| STALE)?
}
#[tauri::command]
pub async fn refresh_github(
    engine: State<'_, Engine>,
    chat_id: String,
    checkout_id: String,
    part: Part,
) -> Result<Pull, String> {
    refresh(&engine, origin(&engine), chat_id, &checkout_id, part, None).await
}
#[tauri::command]
pub async fn link_github(
    engine: State<'_, Engine>,
    chat_id: String,
    checkout_id: String,
    url: String,
) -> Result<Pull, String> {
    refresh(
        &engine,
        origin(&engine),
        chat_id,
        &checkout_id,
        Part::Pull,
        Some(Target::parse(url.trim())?),
    )
    .await
}
#[tauri::command]
pub async fn open_github(
    engine: State<'_, Engine>,
    chat_id: String,
    repository: String,
    number: i64,
) -> Result<(), String> {
    let target = Target::new(repository, number)?;
    if linked(&*db(&engine)?, &chat_id)?.as_ref() != Some(&target) {
        return Err(STALE.into());
    }
    open::that_detached(target.url())
        .map_err(|_| "Couldn’t open the pull request in the browser.".into())
}
