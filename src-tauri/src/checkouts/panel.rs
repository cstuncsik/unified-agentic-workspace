//! Metadata loads never invoke Git. Opening the inspector or pressing refresh
//! requests live discovery and status. The patch is a separate opt-in read.
use super::*;
use lease::Ownership;

#[derive(Deserialize, Serialize, PartialEq)]
pub(crate) struct Branch {
    pub name: String,
    pub tip: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    checkout: Checkout,
    references: i64,
    ownership: Ownership,
    missing: bool,
}

#[derive(Serialize)]
struct Inspection {
    branches: Vec<Branch>,
    status: String,
    patch: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Workspace {
    selected: Option<String>,
    entries: Vec<Entry>,
    inspection: Option<Inspection>,
    warning: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Change {
    Attach {
        path: String,
    },
    Choose {
        id: String,
    },
    Detach,
    Create {
        base: Branch,
        name: String,
    },
    Remove {
        id: String,
        path: String,
        branch: String,
    },
    Recover {
        id: String,
        token: String,
    },
}

fn lookup(e: &Engine, id: &str, retiring: bool) -> Result<Checkout, String> {
    let db = e.db.lock().map_err(|_| DB)?;
    record(&db, id, retiring)
}

fn current(e: &Engine, scope: &Scope) -> Result<Option<String>, String> {
    let db = e.db.lock().map_err(|_| DB)?;
    scope.current(&db)
}

fn inspect(e: &Engine, id: &str, diff: bool) -> Result<Inspection, String> {
    let c = lookup(e, id, false)?;
    let live = git::validate(&c)?;
    register(e, &live, None)?;
    let root = Path::new(&c.path);
    let list = git::text(root, &["worktree", "list", "--porcelain", "-z"])?;
    for field in list
        .split('\0')
        .filter_map(|s| s.strip_prefix("worktree "))
        .take(128)
    {
        if field == c.path {
            continue;
        }
        // A prunable path or a user checkout in another repository is
        // never a reason to forget an existing attachment or claim it.
        if let Ok(other) = git::discover(field) {
            if other.common == c.common {
                register(e, &other, None)?;
            }
        }
    }
    let status = git::text(root, &["status", "--porcelain", "--untracked-files=all"])?;
    let patch = if diff {
        // Do not combine via "diff HEAD". An unstaged reversal can make
        // a staged change disappear from a combined patch.
        let mut patch = String::new();
        for (label, staged) in [("Staged", true), ("Unstaged", false)] {
            let mut args = vec!["diff", "--no-color", "--no-ext-diff", "--no-textconv"];
            if staged {
                args.push("--cached")
            }
            args.push("--");
            let part = git::text(root, &args)?;
            if !part.is_empty() {
                patch.push_str(&format!("{label}\n{part}"));
            }
        }
        // Keep untrusted output bounded before creating per-line DOM nodes.
        if patch.len() > 512 * 1024 || patch.lines().count() > 4000 {
            return Err(
                "The diff exceeds 512 KiB or 4,000 lines. Inspect it locally in Git.".into(),
            );
        }
        Some(patch)
    } else {
        None
    };
    Ok(Inspection {
        branches: branches(&c)?,
        status,
        patch,
    })
}

pub(super) fn load(
    e: &Engine,
    scope: &Scope,
    inspect_git: bool,
    diff: bool,
) -> Result<Workspace, String> {
    let selected = current(e, scope)?;
    let result = selected
        .as_deref()
        .filter(|_| inspect_git)
        .map(|id| inspect(e, id, diff))
        .transpose();
    let (inspection, warning) = match result {
        Ok(inspection) => (inspection, None),
        Err(warning) => (None, Some(warning)),
    };
    let records = {
        let db = e.db.lock().map_err(|_| DB)?;
        let mut stmt=db.prepare("SELECT id FROM checkouts WHERE ?1 OR repository=(SELECT repository FROM checkouts WHERE id=?2) ORDER BY rowid DESC").map_err(sql)?;
        let ids = stmt
            .query_map(params![inspect_git, selected], |r| r.get::<_, String>(0))
            .map_err(sql)?;
        let mut records = vec![];
        for id in ids {
            let c = record(&db, &id.map_err(sql)?, true)?;
            let count = if inspect_git {
                references(&db, &c.id)?
            } else {
                0
            };
            records.push((c, count));
        }
        records
    };
    let mut entries = Vec::new();
    for (checkout, references) in records {
        let missing = inspect_git && !Path::new(&checkout.path).is_dir();
        let ownership = if inspect_git {
            lease::ownership(e.profile(), &checkout)?
        } else {
            Ownership::default()
        };
        entries.push(Entry {
            checkout,
            references,
            ownership,
            missing,
        });
    }
    Ok(Workspace {
        selected,
        entries,
        inspection,
        warning,
    })
}

pub(super) fn apply(
    e: &Engine,
    scope: &Scope,
    expected: Option<&str>,
    change: Change,
) -> Result<(), String> {
    if current(e, scope)?.as_deref() != expected {
        return Err(CHANGED.into());
    }
    if !matches!(change, Change::Remove { .. } | Change::Recover { .. }) {
        let db = e.db.lock().map_err(|_| DB)?;
        scope.authorize_change(&db, expected)?;
    }
    let next = match change {
        Change::Attach { path } => Some(register(e, &git::discover(&path)?, None)?),
        Change::Choose { id } => {
            let old = lookup(e, &id, false)?;
            Some(register(e, &git::validate(&old)?, None)?)
        }
        Change::Detach => None,
        Change::Create { base, name } => {
            let c = lookup(e, expected.ok_or(CHANGED)?, false)?;
            Some(create(e, &c, &base, &name)?)
        }
        Change::Remove { id, path, branch } => {
            let c = lookup(e, &id, true)?;
            if c.path != path || c.branch.as_deref() != Some(&branch) {
                return Err(CHANGED.into());
            }
            return cleanup(e, &c);
        }
        Change::Recover { id, token } => {
            let c = lookup(e, &id, true)?;
            return lease::recover(e, &c, &token);
        }
    };
    select(e, scope, expected, next.as_ref())
}
