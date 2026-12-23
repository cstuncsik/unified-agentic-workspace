//! Attachments are references, never ownership transfers. Only a successful
//! worktree creation inside this profile can confer cleanup authority.
mod git;
mod lease;
mod panel;

pub(crate) use git::{git, git_command, single_link, snapshot};
pub(crate) use lease::{acquire, Lease};
use tauri::{AppHandle, Manager};

use crate::engine::Engine;
use crate::util::new_id;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const DB: &str = "Could not load or save this checkout. Refresh and try again.";
const CHANGED: &str = "The selected checkout changed. Refresh and try again.";
const REFS: &str =
    "Detach all chats (including archived chats) and projects, and finish active jobs first.";
const PROTECTED: &str = "Only a worktree created by UAW at its original location can be removed.";
const BUSY: &str = "Finish the active run before changing this checkout.";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Checkout {
    pub id: String,
    pub repository: String,
    pub path: String,
    pub common: String,
    pub git_dir: String,
    pub identity: String,
    pub branch: Option<String>,
    pub kind: String,
}

fn sql(_: rusqlite::Error) -> String {
    DB.into()
}

fn record(db: &Connection, id: &str, include_retiring: bool) -> Result<Checkout, String> {
    db.query_row("SELECT c.id,c.repository,c.path,r.common,c.git_dir,c.identity,c.branch,c.kind
        FROM checkouts c JOIN repositories r ON c.repository=r.id WHERE c.id=?1 AND (c.retiring=0 OR ?2)",
        params![id,include_retiring],|r|Ok(Checkout{
            id:r.get(0)?,repository:r.get(1)?,path:r.get(2)?,common:r.get(3)?,
            git_dir:r.get(4)?,identity:r.get(5)?,branch:r.get(6)?,kind:r.get(7)?,
        })).map_err(|_|CHANGED.into())
}

pub(crate) fn by_id(db: &Connection, id: &str) -> Result<Checkout, String> {
    record(db, id, false)
}

pub(crate) fn selected(db: &Connection, chat: &str) -> Result<Option<Checkout>, String> {
    let id: Option<String> = db
        .query_row(
            "SELECT checkout_id FROM conversations WHERE id=?1 AND temporary=0",
            [chat],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?
        .flatten();
    id.map(|id| by_id(db, &id)).transpose()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Scope {
    Chat(String),
    Project(String),
}

impl Scope {
    fn current(&self, db: &Connection) -> Result<Option<String>, String> {
        match self {
            Self::Chat(id) => db.query_row(
                "SELECT checkout_id FROM conversations WHERE id=?1 AND temporary=0",
                [id],
                |r| r.get(0),
            ),
            Self::Project(id) => {
                db.query_row("SELECT checkout_id FROM projects WHERE id=?1", [id], |r| {
                    r.get(0)
                })
            }
        }
        .map_err(|_| "Open a saved project or a regular chat to attach a checkout.".into())
    }

    fn authorize_change(&self, db: &Connection, expected: Option<&str>) -> Result<(), String> {
        if self.current(db)?.as_deref() != expected {
            return Err(CHANGED.into());
        }
        let running:bool=match self {
            Self::Chat(id)=>db.query_row(
                "SELECT EXISTS(SELECT 1 FROM runs WHERE conversation_id=?1 AND status IN ('pending','streaming'))",
                [id],|r|r.get(0)),
            Self::Project(id)=>db.query_row(
                "SELECT EXISTS(SELECT 1 FROM runs JOIN conversations c ON c.id=conversation_id
                 WHERE c.project_id=?1 AND status IN ('pending','streaming'))",
                [id],|r|r.get(0)),
        }.map_err(sql)?;
        if running {
            return Err(BUSY.into());
        }
        Ok(())
    }

    fn set(&self, db: &Connection, expected: Option<&str>, id: Option<&str>) -> Result<(), String> {
        self.authorize_change(db, expected)?;
        if let Some(id) = id {
            by_id(db, id)?;
        }
        match self {
            Self::Chat(chat) => db.execute(
                "UPDATE conversations SET checkout_id=?1 WHERE id=?2",
                params![id, chat],
            ),
            Self::Project(project) => db.execute(
                "UPDATE projects SET checkout_id=?1 WHERE id=?2",
                params![id, project],
            ),
        }
        .map_err(sql)?;
        Ok(())
    }
}

fn worktrees(e: &Engine) -> Result<PathBuf, String> {
    let storage = e.profile().worktrees();
    let canonical = storage.canonicalize().map_err(|_| PROTECTED)?;
    let root = storage
        .parent()
        .ok_or(PROTECTED)?
        .canonicalize()
        .map_err(|_| PROTECTED)?;
    if storage.is_symlink() || canonical != root.join("worktrees") {
        return Err(PROTECTED.into());
    }
    Ok(canonical)
}

fn register(e: &Engine, live: &Checkout, managed: Option<&str>) -> Result<Checkout, String> {
    let storage = worktrees(e)?;
    let profile = storage.parent().ok_or(PROTECTED)?;
    let root = Path::new(&live.path);
    if profile.starts_with(root)
        || (root.starts_with(profile) && root.parent() != Some(&storage))
        || Path::new(&live.common).starts_with(profile)
    {
        return Err("Choose a checkout separate from the UAW profile.".into());
    }
    let common_id = git::file_id(Path::new(&live.common))?;
    let mut db = e.db.lock().map_err(|_| DB)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql)?;
    tx.execute("INSERT INTO repositories(id,common,identity) VALUES(?1,?2,?3) ON CONFLICT(common,identity) DO NOTHING",
        params![new_id(),live.common,common_id]).map_err(sql)?;
    let repo: String = tx
        .query_row(
            "SELECT id FROM repositories WHERE common=?1 AND identity=?2",
            params![live.common, common_id],
            |r| r.get(0),
        )
        .map_err(sql)?;
    let id = managed.map(str::to_owned).unwrap_or_else(new_id);
    let kind = if managed.is_some() {
        "managed"
    } else {
        &live.kind
    };
    // Importing a worktree is never evidence of ownership. A moved
    // checkout loses cleanup authority, even if later moved back again.
    let id:String=tx.query_row("INSERT INTO checkouts(id,repository,path,git_dir,identity,branch,kind)
        VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(repository,identity) DO UPDATE SET
        path=excluded.path,git_dir=excluded.git_dir,branch=excluded.branch,
        kind=CASE WHEN path<>excluded.path OR git_dir<>excluded.git_dir THEN excluded.kind ELSE kind END
        WHERE retiring=0 RETURNING id",
        params![id,repo,live.path,live.git_dir,live.identity,live.branch,kind],|r|r.get(0)).map_err(sql)?;
    let checkout = by_id(&tx, &id)?;
    tx.commit().map_err(sql)?;
    Ok(checkout)
}

fn select(
    e: &Engine,
    scope: &Scope,
    expected: Option<&str>,
    next: Option<&Checkout>,
) -> Result<(), String> {
    let mut db = e.db.lock().map_err(|_| DB)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql)?;
    scope.set(&tx, expected, next.map(|c| c.id.as_str()))?;
    tx.commit().map_err(sql)
}

#[cfg(test)]
pub(crate) fn attach(e: &Engine, chat: &str, path: &str) -> Result<Checkout, String> {
    let scope = Scope::Chat(chat.into());
    let old = scope.current(&e.db.lock().unwrap())?;
    let c = register(e, &git::discover(path)?, None)?;
    select(e, &scope, old.as_deref(), Some(&c))?;
    Ok(c)
}

fn branches(c: &Checkout) -> Result<Vec<panel::Branch>, String> {
    let output = git(
        c,
        &[
            "for-each-ref",
            "--format=%(refname:strip=2)%09%(objectname)",
            "refs/heads/",
        ],
    )?;
    output
        .lines()
        .map(|line| {
            let (name, tip) = line.split_once('\t').ok_or(CHANGED)?;
            Ok(panel::Branch {
                name: name.into(),
                tip: tip.into(),
            })
        })
        .collect()
}

fn create(e: &Engine, c: &Checkout, base: &panel::Branch, name: &str) -> Result<Checkout, String> {
    let _registry = lease::registry(e.profile(), c)?;
    let _lease = lease::immediate(e.profile(), c)?;
    let root = Path::new(&c.path);
    if name.starts_with('-')
        || name == "HEAD"
        || name == "@"
        || name.trim() != name
        || name.len() > 200
        || git::text(root, &["check-ref-format", &format!("refs/heads/{name}")]).is_err()
    {
        return Err("Enter a valid branch name.".into());
    }
    git::branch_paths(Path::new(&c.common), name)?;
    let managed = worktrees(e)?;
    if managed.starts_with(root) {
        return Err("Choose a repository outside UAW’s worktree storage.".into());
    }
    let id = new_id();
    let target = managed.join(&id);
    if target.try_exists().map_err(|_| PROTECTED)? || target.is_symlink() {
        return Err(PROTECTED.into());
    }
    let path = git::path_string(&target)?;
    let choices = branches(c)?;
    if !choices.contains(base) {
        return Err("Branch tip changed. Refresh and review the new base.".into());
    }
    if choices.iter().any(|b| b.name == name) && name != base.name {
        return Err("That branch already exists. Choose it as the base to use it.".into());
    }
    // Existing branches can only be checked out if Git considers them
    // unused. New branches use the reviewed object ID, never a revspec.
    if name == base.name {
        let branch = format!("branch refs/heads/{name}");
        if git(c, &["worktree", "list", "--porcelain", "-z"])?
            .split('\0')
            .any(|field| field == branch)
        {
            return Err("That branch already has a checkout. Use the existing checkout or name a new branch.".into());
        }
        git(c, &["worktree", "add", "--", &path, name])?;
    } else {
        git(
            c,
            &[
                "worktree",
                "add",
                "--no-track",
                "-b",
                name,
                "--",
                &path,
                &base.tip,
            ],
        )?;
    }
    let live = git::discover(&path)?;
    if live.path != path
        || live.common != c.common
        || live.kind != "user"
        || live.branch.as_deref() != Some(name)
    {
        return Err(PROTECTED.into());
    }
    register(e, &live, Some(&id))
}

fn references(db: &Connection, id: &str) -> Result<i64, String> {
    db.query_row(
        "SELECT (SELECT count(*) FROM conversations WHERE checkout_id=?1)
        + (SELECT count(*) FROM projects WHERE checkout_id=?1)
        + (SELECT count(*) FROM runs WHERE status IN ('pending','streaming') AND tools IS NOT NULL
           AND EXISTS(SELECT 1 FROM json_tree(runs.tools) WHERE atom=?1))",
        [id],
        |r| r.get(0),
    )
    .map_err(sql)
}

fn cleanup(e: &Engine, c: &Checkout) -> Result<(), String> {
    let _registry = lease::registry(e.profile(), c)?;
    let path = worktrees(e)?.join(&c.id);
    if c.kind != "managed"
        || path != Path::new(&c.path)
        || path.canonicalize().map_err(|_| PROTECTED)? != path
    {
        return Err(PROTECTED.into());
    }
    let lease = lease::immediate(e.profile(), c)?;
    let primary = {
        let mut db = e.db.lock().map_err(|_| DB)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql)?;
        if references(&tx, &c.id)? != 0 {
            return Err(REFS.into());
        }
        if record(&tx, &c.id, true)? != *c {
            return Err(CHANGED.into());
        }
        let id: String = tx
            .query_row(
                "SELECT id FROM checkouts WHERE repository=?1 AND kind='primary'",
                [&c.repository],
                |r| r.get(0),
            )
            .map_err(|_| "Attach the primary checkout before removing this worktree.")?;
        let primary = by_id(&tx, &id)?;
        // Block new references across processes without keeping a write
        // transaction open while Git runs. A crash leaves a retryable row.
        tx.execute("UPDATE checkouts SET retiring=1 WHERE id=?1", [&c.id])
            .map_err(sql)?;
        tx.commit().map_err(sql)?;
        primary
    };
    let result = (|| {
        if git::validate(c)?.branch != c.branch || c.branch.is_none() {
            return Err("The branch changed or HEAD is detached. Check Git and refresh.".into());
        }
        // Git status deliberately hides assume-unchanged and skip-worktree
        // entries. A clean report alone cannot authorize their deletion.
        if git(c, &["ls-files", "-v", "--stage", "-z"])?
            .split_terminator('\0')
            .any(|entry| !entry.starts_with("H ") || entry.starts_with("H 160000 "))
        {
            return Err(
                "Submodules, conflicts or hidden index entries require manual cleanup in Git."
                    .into(),
            );
        }
        if !git(
            c,
            &[
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--ignored",
                "--ignore-submodules=all",
            ],
        )?
        .is_empty()
        {
            return Err(
                "Save all changes, including ignored and untracked files, before removal.".into(),
            );
        }
        git(&primary, &["worktree", "remove", "--", &c.path]).map(|_| ())
    })();
    let finalize = if result.is_ok() {
        "DELETE FROM checkouts WHERE id=?1"
    } else {
        "UPDATE checkouts SET retiring=0 WHERE id=?1"
    };
    let saved =
        e.db.lock()
            .map_err(|_| DB.to_owned())
            .and_then(|db| db.execute(finalize, [&c.id]).map_err(sql));
    if saved.is_err() {
        lease.quarantine();
        return Err("Cleanup outcome uncertain. Inspect Git, then recover writer access.".into());
    }
    result
}

#[cfg(test)]
mod tests;

#[tauri::command]
pub(crate) async fn workspace(
    app: AppHandle,
    scope: Scope,
    inspect: bool,
    diff: bool,
) -> Result<panel::Workspace, String> {
    tauri::async_runtime::spawn_blocking(move || {
        panel::load(&app.state::<Engine>(), &scope, inspect, diff)
    })
    .await
    .map_err(|_| DB)?
}

#[tauri::command]
pub(crate) async fn change_checkout(
    app: AppHandle,
    scope: Scope,
    expected: Option<String>,
    change: panel::Change,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        panel::apply(&app.state::<Engine>(), &scope, expected.as_deref(), change)
    })
    .await
    .map_err(|_| DB)?
}
