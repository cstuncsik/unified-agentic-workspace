//! Construct a tree from the reviewed bytes and HEAD, never from the user's
//! staging area. Prepare a second copy of the live index to preserve unrelated
//! staging. Publish with Git's index lock and a compare-and-swap of the ref.
use super::{
    checkouts::{self, git, git_command},
    files::{self, Change, Content},
    Checkout, Value, CHANGED, MAX,
};
use serde::Serialize;
use std::{fs, io::Write, path::Path, process::Stdio};

const ERROR: &str =
    "Cannot safely commit. Check the local Git identity, branch, index lock and file selection.";
const STAGED: &str =
    "Select only changed, unstaged text files. Finish any conflict, merge or rebase in Git first.";

#[derive(Serialize, PartialEq)]
pub(super) struct Commit {
    changes: Vec<Change>,
    parent: String,
    branch: String,
    author: String,
    email: String,
    message: String,
}

pub(super) fn review(c: &Checkout, args: &Value) -> Result<Commit, String> {
    let branch = git(c, &["symbolic-ref", "--quiet", "HEAD"])?
        .trim_end()
        .to_owned();
    if !branch.starts_with("refs/heads/")
        || branch.strip_prefix("refs/heads/") != c.branch.as_deref()
    {
        return Err(ERROR.into());
    }
    let parent = git(c, &["rev-parse", "--verify", "HEAD"])?
        .trim_end()
        .to_owned();
    let author = git(c, &["config", "--local", "--get", "user.name"])
        .map_err(|_| ERROR)?
        .trim_end()
        .to_owned();
    let email = git(c, &["config", "--local", "--get", "user.email"])
        .map_err(|_| ERROR)?
        .trim_end()
        .to_owned();
    let message = args["message"].as_str().ok_or(ERROR)?.to_owned();
    if [&author, &email]
        .iter()
        .any(|v| v.trim().is_empty() || v.contains(['<', '>']) || v.chars().any(char::is_control))
        || message.trim().is_empty()
        || message.contains('\0')
    {
        return Err(ERROR.into());
    }
    if [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
        "index.lock",
    ]
    .iter()
    .any(|s| Path::new(&c.git_dir).join(s).exists())
        || !git(c, &["ls-files", "--unmerged"])?.is_empty()
    {
        return Err(STAGED.into());
    }
    let mut changes = vec![];
    for value in args["paths"].as_array().ok_or(ERROR)? {
        let path = value.as_str().ok_or(ERROR)?;
        let after = files::read(c, path)?.ok_or(STAGED)?;
        if !git(
            c,
            &[
                "diff",
                "--cached",
                "--no-ext-diff",
                "--no-textconv",
                "--name-only",
                "HEAD",
                "--",
                path,
            ],
        )?
        .is_empty()
        {
            return Err(STAGED.into());
        }
        let entry = git(c, &["ls-tree", "-z", &parent, "--", path])?;
        let before = if entry.is_empty() {
            if git(
                c,
                &[
                    "ls-files",
                    "--others",
                    "--exclude-standard",
                    "-z",
                    "--",
                    path,
                ],
            )? != format!("{path}\0")
            {
                return Err(STAGED.into());
            }
            None
        } else {
            let (meta, name) = entry.split_once('\t').ok_or(STAGED)?;
            let fields = meta.split_whitespace().collect::<Vec<_>>();
            let [mode, "blob", oid] = fields.as_slice() else {
                return Err(STAGED.into());
            };
            if name != format!("{path}\0") || !matches!(*mode, "100644" | "100755") {
                return Err(STAGED.into());
            }
            let text = git(c, &["cat-file", "blob", oid])?;
            if text.len() > MAX || text.contains('\0') {
                return Err(STAGED.into());
            }
            Some(Content {
                text,
                mode: mode.to_string(),
            })
        };
        if before.as_ref() == Some(&after) {
            return Err(STAGED.into());
        }
        changes.push(Change {
            path: path.to_owned(),
            before,
            after,
        });
    }
    Ok(Commit {
        changes,
        parent,
        branch,
        author,
        email,
        message,
    })
}

fn run(
    c: &Checkout,
    index: &Path,
    args: &[&str],
    input: Option<&str>,
    author: &Commit,
    authorize: &impl Fn() -> Result<(), String>,
) -> Result<String, String> {
    let mut cmd = git_command(c)?;
    cmd.env("GIT_INDEX_FILE", index)
        .env("GIT_AUTHOR_NAME", &author.author)
        .env("GIT_COMMITTER_NAME", &author.author)
        .env("GIT_AUTHOR_EMAIL", &author.email)
        .env("GIT_COMMITTER_EMAIL", &author.email)
        .args(args)
        .stdout(Stdio::piped());
    if input.is_some() {
        cmd.stdin(Stdio::piped());
    }
    authorize()?;
    let mut child = cmd.spawn().map_err(|_| ERROR)?;
    let written = input.is_none_or(|s| {
        child
            .stdin
            .take()
            .is_some_and(|mut pipe| pipe.write_all(s.as_bytes()).is_ok())
    });
    let out = child.wait_with_output().map_err(|_| ERROR)?;
    if !written || !out.status.success() {
        return Err(ERROR.into());
    }
    Ok(String::from_utf8(out.stdout)
        .map_err(|_| ERROR)?
        .trim_end()
        .to_owned())
}

pub(super) fn apply(
    c: &Checkout,
    commit: &Commit,
    snapshot: &str,
    authorize: impl Fn() -> Result<(), String>,
) -> Result<String, String> {
    let dir = Path::new(&c.git_dir);
    let live = dir.join("index");
    if !fs::symlink_metadata(&live).is_ok_and(|m| m.is_file()) {
        return Err(ERROR.into());
    }
    let tmp = tempfile::tempdir().map_err(|_| ERROR)?;
    let proposed = tmp.path().join("tree");
    let preserved = tmp.path().join("index");
    let invoke = |index: &Path, args: &[&str], input: Option<&str>| {
        authorize()?;
        run(c, index, args, input, commit, &authorize)
    };
    // Keep Git from racing publication. No lock is overwritten or removed
    // unless created by this invocation. A failed CAS leaves HEAD and staging intact.
    authorize()?;
    let lock_path = dir.join("index.lock");
    let lock = fs::File::options()
        .write(true)
        .create_new(true)
        .open(&lock_path)
        .map_err(|_| ERROR)?;
    let mut lock = tempfile::NamedTempFile::from_parts(
        lock,
        tempfile::TempPath::try_from_path(&lock_path).map_err(|_| ERROR)?,
    );
    // Hold the lock throughout the copy. Otherwise Git could replace
    // the index and restore the approved bytes before the final check.
    authorize()?;
    if checkouts::snapshot(c)? != snapshot {
        return Err(CHANGED.into());
    }
    fs::copy(&live, &preserved).map_err(|_| ERROR)?;
    invoke(&proposed, &["read-tree", &commit.parent], None)?;
    for change in &commit.changes {
        let id = invoke(
            &proposed,
            &["hash-object", "-w", "--no-filters", "--stdin"],
            Some(&change.after.text),
        )?;
        for index in [&proposed, &preserved] {
            invoke(
                index,
                &[
                    "update-index",
                    "--add",
                    "--cacheinfo",
                    &change.after.mode,
                    &id,
                    &change.path,
                ],
                None,
            )?;
        }
    }
    let tree = invoke(&proposed, &["write-tree"], None)?;
    let oid = invoke(
        &proposed,
        &["commit-tree", &tree, "-p", &commit.parent, "-F", "-"],
        Some(&commit.message),
    )?;
    std::io::copy(
        &mut fs::File::open(preserved).map_err(|_| ERROR)?,
        &mut lock,
    )
    .map_err(|_| ERROR)?;
    lock.as_file().sync_all().map_err(|_| ERROR)?;
    if checkouts::snapshot(c)? != snapshot {
        return Err(CHANGED.into());
    }
    for change in &commit.changes {
        if files::read(c, &change.path)?.as_ref() != Some(&change.after) {
            return Err(CHANGED.into());
        }
    }
    invoke(
        &proposed,
        &[
            "update-ref",
            "--no-deref",
            &commit.branch,
            &oid,
            &commit.parent,
        ],
        None,
    )?;
    lock.persist(&live).map_err(|_|"The commit succeeded but the index could not be updated. Inspect Git status before continuing.")?;
    Ok(oid)
}
