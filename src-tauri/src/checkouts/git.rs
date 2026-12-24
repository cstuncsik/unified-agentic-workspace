//! Local Git only. Every operation (including status) goes through the same
//! preflight. A configured filter can execute even for a seemingly harmless
//! inspection. The legacy service's no-hook and no-external-diff guards are
//! necessary but insufficient for working with arbitrary local repositories.
use super::Checkout;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MISSING: &str =
    "This checkout moved, was replaced or is unavailable. Attach it again by path.";
const INVALID: &str = "Choose a local Git checkout with accessible metadata.";
const CONFIG: &str = "Git inspection blocked. This checkout uses configuration includes, filters, partial clones or a custom work tree. Use a standalone local checkout.";
const FAILED: &str =
    "Git could not complete this operation. Check the checkout, branch and local permissions.";
const MAX_GIT_BYTES: u64 = 8 * 1024 * 1024;
const LIMIT: &str =
    "Changes exceed the local review limit. Reduce the diff or untracked files and refresh.";

#[cfg(windows)]
const NULL: &str = "NUL";
#[cfg(not(windows))]
const NULL: &str = "/dev/null";

fn command(repo: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.env_clear().stdin(Stdio::null()).stderr(Stdio::null());
    for key in ["SystemRoot", "WINDIR", "TEMP", "TMP", "PATH"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", NULL)
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("LC_ALL", "C")
        .arg("--no-pager")
        .arg("-C")
        .arg(repo);
    for option in [
        "core.fsmonitor=",
        "core.untrackedCache=false",
        "core.quotePath=true",
        "core.pager=cat",
        "color.ui=false",
        "submodule.recurse=false",
        "diff.ignoreSubmodules=all",
        "gc.auto=0",
        "maintenance.auto=false",
        "commit.gpgSign=false",
        "log.showSignature=false",
        "status.showStash=false",
        "branch.autoSetupMerge=false",
        "checkout.workers=1",
    ] {
        cmd.arg("-c").arg(option);
    }
    for key in [
        "core.hooksPath",
        "core.attributesFile",
        "core.excludesFile",
        "diff.orderFile",
    ] {
        cmd.arg("-c").arg(format!("{key}={NULL}"));
    }
    cmd
}

fn run(repo: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut child = command(repo)
        .args(args)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "Git is unavailable. Install Git to use checkouts.")?;
    let mut bytes = Vec::new();
    let result = child
        .stdout
        .take()
        .expect("piped output")
        .take(MAX_GIT_BYTES + 1)
        .read_to_end(&mut bytes);
    let status = child.wait().map_err(|_| FAILED)?;
    if bytes.len() as u64 > MAX_GIT_BYTES {
        return Err(LIMIT.into());
    }
    if !status.success() || result.is_err() {
        return Err(FAILED.into());
    }
    Ok(bytes)
}

pub(super) fn text(repo: &Path, args: &[&str]) -> Result<String, String> {
    String::from_utf8(run(repo, args)?).map_err(|_| "Git output contains non-UTF-8 text.".into())
}

pub(super) fn path_string(path: &Path) -> Result<String, String> {
    let path = path.to_str().ok_or(INVALID)?;
    if path.chars().any(char::is_control) {
        return Err(INVALID.into());
    }
    Ok(path.to_owned())
}

// Follow user-selected checkout aliases once, never symlinks in metadata.
fn canonical(path: &str) -> Result<PathBuf, String> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return Err("Enter the absolute path to a local repository.".into());
    }
    #[cfg(windows)]
    if matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if !matches!(p.kind(),std::path::Prefix::Disk(_)|std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(INVALID.into());
    }
    path.canonicalize().map_err(|_| MISSING.into())
}

pub(super) fn file_id(path: &Path) -> Result<String, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| MISSING)?;
    if !meta.is_dir() {
        return Err(MISSING.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(format!(
            "{}:{}:{:?}",
            meta.dev(),
            meta.ino(),
            meta.created().ok()
        ))
    }
    #[cfg(not(unix))]
    Ok(format!(
        "{}:{:?}",
        path_string(path)?,
        meta.created().map_err(|_| MISSING)?
    ))
}

fn check_config(root: &Path, config: &Path) -> Result<(), String> {
    if !config.try_exists().map_err(|_| CONFIG)? {
        return Ok(());
    }
    if !fs::symlink_metadata(config).map_err(|_| CONFIG)?.is_file() {
        return Err(CONFIG.into());
    }
    // Run config parsing outside the candidate repository. Even rev-parse
    // can read include.path before reporting the location of its config.
    let keys = text(
        root.ancestors().last().ok_or(INVALID)?,
        &[
            "config",
            "--file",
            &path_string(config)?,
            "--null",
            "--name-only",
            "--no-includes",
            "--list",
        ],
    )?;
    for key in keys.split('\0') {
        let key = key.to_ascii_lowercase();
        if key.starts_with("include.")
            || key.starts_with("includeif.")
            || key.starts_with("filter.")
            || key == "core.worktree"
            || key == "core.alternaterefscommand"
            || key == "extensions.partialclone"
            || key.ends_with(".promisor")
        {
            return Err(CONFIG.into());
        }
    }
    Ok(())
}

/// Reject links, pipes and device nodes in Git's metadata before any
/// status, diff or mutation. A checkout with a separate arbitrary gitdir
/// has no supported ownership model. Linked worktrees need a verified
/// backlink from the shared registry.
fn regular(path: &Path, directory: bool) -> Result<(), String> {
    let m = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(INVALID.into()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(INVALID.into());
        }
    }
    if (directory && !m.is_dir()) || (!directory && !m.is_file()) {
        return Err(INVALID.into());
    }
    Ok(())
}

pub(crate) fn single_link(file: &fs::File) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        file.metadata().is_ok_and(|m| m.nlink() == 1)
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the borrowed file handle and output buffer are live for the call.
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
        ok != 0 && info.nNumberOfLinks == 1
    }
}

// Git appends to reflogs in place. A regular file can still alias a file
// outside the repository. Object files in local clones may legitimately
// have multiple links and do not require this check.
fn reflog(path: &Path) -> Result<(), String> {
    regular(path, false)?;
    let mut options = fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    match options.open(path) {
        Ok(file) if single_link(&file) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(INVALID.into()),
    }
}

pub(super) fn branch_paths(common: &Path, name: &str) -> Result<(), String> {
    for dir in ["refs/heads", "logs/refs/heads"] {
        let mut path = common.join(dir);
        let mut parts = Path::new(name).components().peekable();
        while let Some(component) = parts.next() {
            if !matches!(component, std::path::Component::Normal(_)) {
                return Err(INVALID.into());
            }
            path.push(component);
            if parts.peek().is_some() {
                regular(&path, true)?;
            } else if dir == "logs/refs/heads" {
                reflog(&path)?;
            } else {
                regular(&path, false)?;
            }
        }
    }
    Ok(())
}

fn metadata(common: &Path, git_dir: &Path) -> Result<(), String> {
    for dir in [
        "objects",
        "objects/info",
        "objects/pack",
        "refs",
        "refs/heads",
        "logs",
        "logs/refs",
        "logs/refs/heads",
        "worktrees",
        "info",
    ] {
        regular(&common.join(dir), true)?;
    }
    for path in ["config", "packed-refs", "info/attributes", "info/exclude"] {
        regular(&common.join(path), false)?;
    }
    for path in ["HEAD", "commondir", "config.worktree", "index"] {
        regular(&git_dir.join(path), false)?;
    }
    regular(&git_dir.join("logs"), true)?;
    reflog(&git_dir.join("logs/HEAD"))?;
    if common
        .join("objects/info/alternates")
        .try_exists()
        .map_err(|_| INVALID)?
    {
        return Err(CONFIG.into());
    }
    Ok(())
}

fn pointer(path: &Path, prefix: &str) -> Result<PathBuf, String> {
    regular(path, false)?;
    let mut options = fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut value = String::new();
    options
        .open(path)
        .map_err(|_| INVALID)?
        .take(8193)
        .read_to_string(&mut value)
        .map_err(|_| INVALID)?;
    let target = value
        .strip_prefix(prefix)
        .ok_or(INVALID)?
        .trim_end_matches(['\r', '\n']);
    if target.is_empty() || value.len() > 8192 || target.chars().any(char::is_control) {
        return Err(INVALID.into());
    }
    canonical(&path_string(&path.parent().ok_or(INVALID)?.join(target))?)
}

// Resolve the normal primary and linked-worktree layouts without running
// Git in an untrusted working directory. Verify these against Git afterwards.
fn preflight(input: &Path) -> Result<(&Path, PathBuf, PathBuf), String> {
    let root = input
        .ancestors()
        .find(|p| {
            let dot = p.join(".git");
            dot.exists() || dot.is_symlink()
        })
        .ok_or(INVALID)?;
    let anchor = root.join(".git");
    regular(&anchor, anchor.is_dir())?;
    let (git_dir, common) = if anchor.is_dir() {
        if anchor.join("commondir").try_exists().map_err(|_| INVALID)? {
            return Err(INVALID.into());
        }
        (anchor.clone(), anchor)
    } else {
        let git_dir = pointer(&anchor, "gitdir: ")?;
        let common = pointer(&git_dir.join("commondir"), "")?;
        if git_dir.parent() != Some(&common.join("worktrees"))
            || pointer(&git_dir.join("gitdir"), "")? != anchor
        {
            return Err(INVALID.into());
        }
        (git_dir, common)
    };
    metadata(&common, &git_dir)?;
    check_config(root, &common.join("config"))?;
    check_config(root, &git_dir.join("config.worktree"))?;
    Ok((root, git_dir, common))
}

pub(super) fn discover(path: &str) -> Result<Checkout, String> {
    let input = canonical(path)?;
    let (root, git_dir, common) = preflight(&input)?;
    let info = text(
        &input,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ],
    )?;
    let parts = info.lines().collect::<Vec<_>>();
    let [top, admin, shared] = parts.as_slice() else {
        return Err(INVALID.into());
    };
    if root != canonical(top)? || git_dir != canonical(admin)? || common != canonical(shared)? {
        return Err(INVALID.into());
    }
    let branch = text(root, &["symbolic-ref", "--quiet", "HEAD"])
        .ok()
        .and_then(|b| {
            b.trim_end()
                .strip_prefix("refs/heads/")
                .map(ToOwned::to_owned)
        });
    if let Some(name) = branch.as_deref() {
        branch_paths(&common, name)?;
    }
    let identity = format!(
        "{}|{}|{}",
        file_id(root)?,
        file_id(&git_dir)?,
        file_id(&common)?
    );
    Ok(Checkout {
        id: String::new(),
        repository: String::new(),
        branch,
        identity,
        path: path_string(root)?,
        common: path_string(&common)?,
        git_dir: path_string(&git_dir)?,
        kind: if git_dir == common { "primary" } else { "user" }.to_owned(),
    })
}

pub(super) fn validate(c: &Checkout) -> Result<Checkout, String> {
    let live = discover(&c.path)?;
    if live.path != c.path
        || live.git_dir != c.git_dir
        || live.common != c.common
        || live.identity != c.identity
    {
        return Err(MISSING.into());
    }
    Ok(live)
}

pub(crate) fn git_command(c: &Checkout) -> Result<Command, String> {
    if validate(c)?.branch != c.branch {
        return Err(super::CHANGED.into());
    }
    // Loose object writes target a directory named for the first byte.
    let objects = Path::new(&c.common).join("objects");
    for entry in fs::read_dir(&objects).map_err(|_| INVALID)? {
        let entry = entry.map_err(|_| INVALID)?;
        if entry.file_name().len() == 2 {
            regular(&entry.path(), true)?;
        }
    }
    Ok(command(Path::new(&c.path)))
}

pub(crate) fn git(c: &Checkout, args: &[&str]) -> Result<String, String> {
    validate(c)?;
    text(Path::new(&c.path), args)
}

fn hash_file(hasher: &mut Sha256, path: &Path, remaining: &mut u64) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|_| MISSING)?;
    if meta.is_symlink() {
        hasher.update(path_string(&fs::read_link(path).map_err(|_| MISSING)?)?.as_bytes());
        return Ok(());
    }
    if !meta.is_file() || meta.len() > *remaining {
        return Err(LIMIT.into());
    }
    let mut options = fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut file = options
        .open(path)
        .map_err(|_| MISSING)?
        .take(*remaining + 1);
    hasher.update(meta.len().to_le_bytes());
    let copied = std::io::copy(&mut file, hasher).map_err(|_| MISSING)?;
    if copied != meta.len() {
        return Err(MISSING.into());
    }
    *remaining -= copied;
    Ok(())
}

/// The index and the checkout may contain different versions of the same
/// file. Include both, plus content of all untracked, non-ignored files.
/// A caller that targets ignored files must also bind those inputs directly.
pub(crate) fn snapshot(c: &Checkout) -> Result<String, String> {
    let live = validate(c)?;
    if live.branch != c.branch {
        return Err("Branch changed. Refresh the Git panel and review the checkout again.".into());
    }
    let root = Path::new(&c.path);
    let mut h = Sha256::new();
    h.update(live.identity.as_bytes());
    h.update(live.branch.as_deref().unwrap_or("").as_bytes());
    for args in [
        &[
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
        ][..],
        &["ls-files", "--stage", "-z"],
        &[
            "diff",
            "--binary",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--",
        ],
    ] {
        let bytes = run(root, args)?;
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(bytes);
    }
    let mut remaining = 64 * 1024 * 1024;
    for path in [
        Path::new(&c.common).join("config"),
        Path::new(&c.git_dir).join("config.worktree"),
        Path::new(&c.git_dir).join("index"),
    ] {
        if path.try_exists().map_err(|_| MISSING)? {
            hash_file(&mut h, &path, &mut remaining)?;
        }
    }
    let names = text(root, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    for name in names.split_terminator('\0') {
        let target = root.join(name);
        if !target.starts_with(root)
            || target
                .parent()
                .is_none_or(|p| p.canonicalize().as_deref().ok() != Some(p))
        {
            return Err(MISSING.into());
        }
        h.update(name.as_bytes());
        h.update([0]);
        hash_file(&mut h, &target, &mut remaining)?;
    }
    Ok(format!("{:x}", h.finalize()))
}
