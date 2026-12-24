use super::{Checkout, CHANGED, MAX};
use serde::Serialize;
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

const PATH:&str="Use a checkout-relative path to a regular, unlinked text file in an existing directory. Git metadata is off limits.";

#[derive(Serialize, PartialEq)]
pub(super) struct Content {
    pub text: String,
    pub mode: String,
}
#[derive(Serialize, PartialEq)]
pub(super) struct Change {
    pub path: String,
    pub before: Option<Content>,
    pub after: Content,
}

// Reject ambiguity on all platforms, including DOS device and short names,
// NTFS streams, pathspecs, alternate separators and Git's HFS aliases.
fn components(path: &str) -> Result<Vec<&str>, String> {
    let parts: Vec<_> = path.split('/').collect();
    for s in &parts {
        let name = s
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_lowercase();
        if s.is_empty()
            || *s == "."
            || s.ends_with(['.', ' '])
            || s.eq_ignore_ascii_case(".git")
            || s.chars()
                .any(|c| c.is_control() || !c.is_ascii() || "\\:~*?[]".contains(c))
            || matches!(
                name.as_str(),
                "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
            )
            || (name.len() == 4
                && (name.starts_with("com") || name.starts_with("lpt"))
                && name.ends_with(|c: char| c.is_ascii_digit()))
        {
            return Err(PATH.into());
        }
    }
    Ok(parts)
}

// Pin the parent, stage bytes next to the destination, and publish in a
// single filesystem operation. No write or truncate touches an existing
// destination descriptor. Check ownership again even on cleanup.
#[cfg(unix)]
mod platform {
    use super::*;
    use std::{
        ffi::CString,
        os::fd::{AsRawFd, FromRawFd},
        os::unix::fs::{MetadataExt, OpenOptionsExt},
    };

    pub(super) struct Parent(File);

    impl Parent {
        pub fn pin(root: &Path, dirs: &[&str]) -> io::Result<Self> {
            let mut parent = Self(
                File::options()
                    .read(true)
                    .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                    .open(root)?,
            );
            for name in dirs {
                parent = Self(parent.at(name, libc::O_RDONLY | libc::O_DIRECTORY)?);
                // Reject crossing into a nested repository.
                if !matches!(parent.open(".git",false),Err(e) if e.kind()==io::ErrorKind::NotFound)
                {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
            }
            Ok(parent)
        }

        fn at(&self, name: &str, flags: libc::c_int) -> io::Result<File> {
            let name = CString::new(name)?;
            // SAFETY: the pinned directory and NUL-terminated component outlive
            // openat. Only successful, newly owned descriptors become Files.
            let fd = unsafe {
                libc::openat(
                    self.0.as_raw_fd(),
                    name.as_ptr(),
                    flags | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
                    0o600 as libc::c_int,
                )
            };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(unsafe { File::from_raw_fd(fd) })
        }
        pub fn open(&self, name: &str, write: bool) -> io::Result<File> {
            self.at(name, if write { libc::O_RDWR } else { libc::O_RDONLY })
        }
        pub fn create(&self, name: &str) -> io::Result<File> {
            self.at(name, libc::O_RDWR | libc::O_CREAT | libc::O_EXCL)
        }
        pub fn matches(&self, other: &Self) -> bool {
            same(&self.0, &other.0)
        }

        pub fn publish(&self, tmp: &str, target: &str, replace: bool) -> io::Result<()> {
            let fd = self.0.as_raw_fd();
            let (src, dst) = (CString::new(tmp)?, CString::new(target)?);
            // SAFETY: both names are single components relative to the same
            // live directory. linkat fails if a concurrent creator won.
            let result = unsafe {
                if replace {
                    libc::renameat(fd, src.as_ptr(), fd, dst.as_ptr())
                } else {
                    libc::linkat(fd, src.as_ptr(), fd, dst.as_ptr(), 0)
                }
            };
            if result == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        }
        pub fn discard(&self, name: &str) {
            if let Ok(name) = CString::new(name) {
                // SAFETY: the pinned directory and name outlive unlinkat.
                unsafe {
                    libc::unlinkat(self.0.as_raw_fd(), name.as_ptr(), 0);
                }
            }
        }
    }
    pub fn identity(file: &File) -> io::Result<(u64, u64)> {
        let m = file.metadata()?;
        Ok((m.dev(), m.ino()))
    }
    pub fn preserve(source: &File, stage: &File) -> io::Result<()> {
        let a = source.metadata()?;
        let b = stage.metadata()?;
        if a.uid() != b.uid()
            || a.gid() != b.gid()
            || a.mode() & 0o7000 != 0
            || a.permissions().readonly()
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // Do not silently discard security metadata. Preserve native ACLs
        // and extended attributes on macOS. On Linux refuse annotated files
        // or inherited ACLs rather than publish a less restrictive copy.
        #[cfg(target_os = "macos")]
        {
            // SAFETY: both descriptors are live, null requests default state.
            let result = unsafe {
                libc::fcopyfile(
                    source.as_raw_fd(),
                    stage.as_raw_fd(),
                    std::ptr::null_mut(),
                    libc::COPYFILE_ACL | libc::COPYFILE_XATTR,
                )
            };
            if result != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        #[cfg(target_os = "linux")]
        for file in [source, stage] {
            // SAFETY: a null pointer with length zero requests the list size.
            if unsafe { libc::flistxattr(file.as_raw_fd(), std::ptr::null_mut(), 0) } != 0 {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
        }
        stage.set_permissions(a.permissions())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{
        os::windows::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt},
            io::AsRawHandle,
        },
        path::PathBuf,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, MoveFileExW, ReplaceFileW, BY_HANDLE_FILE_INFORMATION,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    pub(super) struct Parent {
        path: PathBuf,
        handles: Vec<File>,
    }
    impl Parent {
        pub fn pin(root: &Path, dirs: &[&str]) -> io::Result<Self> {
            let path = dirs.iter().fold(root.to_owned(), |p, s| p.join(s));
            let mut chain: Vec<_> = path.ancestors().filter(|p| p.parent().is_some()).collect();
            let mut handles = Vec::new();
            // Do not share DELETE on any ancestor. OPEN_REPARSE_POINT alone
            // only protects the last component of a Windows path.
            while let Some(dir) = chain.pop() {
                let file = File::options()
                    .access_mode(FILE_READ_ATTRIBUTES)
                    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                    .open(dir)?;
                let info = file.metadata()?;
                if !info.is_dir()
                    || info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                    || (dir != root && dir.starts_with(root) && dir.join(".git").try_exists()?)
                {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                handles.push(file);
            }
            if path.canonicalize()? != path || handles.is_empty() {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(Self { path, handles })
        }
        pub fn matches(&self, other: &Self) -> bool {
            self.path == other.path
                && self
                    .handles
                    .iter()
                    .zip(&other.handles)
                    .all(|(a, b)| same(a, b))
        }
        pub fn open(&self, name: &str, write: bool) -> io::Result<File> {
            let path = self.path.join(name);
            let f = File::options()
                .read(true)
                .write(write)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&path)?;
            if f.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                || path.canonicalize()? != path
            {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(f)
        }
        pub fn create(&self, name: &str) -> io::Result<File> {
            File::options()
                .read(true)
                .write(true)
                .create_new(true)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(self.path.join(name))
        }
        pub fn publish(&self, tmp: &str, target: &str, replace: bool) -> io::Result<()> {
            let wide = |s: &str| {
                self.path
                    .join(s)
                    .as_os_str()
                    .encode_wide()
                    .chain([0])
                    .collect::<Vec<_>>()
            };
            let (src, dst) = (wide(tmp), wide(target));
            // SAFETY: both absolute paths are NUL-terminated and the ancestor
            // handles remain open. ReplaceFile preserves the original DACL.
            let result = unsafe {
                if replace {
                    ReplaceFileW(
                        dst.as_ptr(),
                        src.as_ptr(),
                        std::ptr::null(),
                        0,
                        std::ptr::null(),
                        std::ptr::null(),
                    )
                } else {
                    MoveFileExW(src.as_ptr(), dst.as_ptr(), 0)
                }
            };
            if result != 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        }
        pub fn discard(&self, name: &str) {
            let _ = std::fs::remove_file(self.path.join(name));
        }
    }
    pub fn identity(f: &File) -> io::Result<(u64, u64)> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: valid open handle, writable buffer for the call.
        if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((
            u64::from(info.dwVolumeSerialNumber),
            (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        ))
    }
}
use platform::{identity, Parent};

fn same(a: &File, b: &File) -> bool {
    matches!((identity(a),identity(b)),(Ok(a),Ok(b)) if a==b)
}

fn pin(root: &Path, dirs: &[&str]) -> Result<Parent, String> {
    let pinned = Parent::pin(root, dirs).map_err(|_| PATH)?;
    #[cfg(unix)]
    if root.canonicalize().as_deref().ok() != Some(root) {
        return Err(PATH.into());
    }
    Ok(pinned)
}

fn contents(file: &mut File, limit: usize) -> Result<Content, String> {
    let meta = file.metadata().map_err(|_| PATH)?;
    if !meta.is_file() || meta.len() > limit as u64 || !crate::checkouts::single_link(file) {
        return Err(PATH.into());
    }
    #[cfg(unix)]
    let executable = {
        use std::os::unix::fs::MetadataExt;
        meta.mode() & 0o100 != 0
    };
    #[cfg(windows)]
    let executable = false;
    let mut text = String::new();
    file.take(limit as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|_| PATH)?;
    if text.contains('\0') || text.len() > limit {
        return Err(PATH.into());
    }
    Ok(Content {
        text,
        mode: if executable { "100755" } else { "100644" }.into(),
    })
}
pub(super) fn read(c: &Checkout, path: &str) -> Result<Option<Content>, String> {
    let root = Path::new(&c.path);
    let parts = components(path)?;
    let (name, dirs) = parts.split_last().ok_or(PATH)?;
    let parent = pin(root, dirs)?;
    match parent.open(name, false) {
        Ok(mut f) => contents(&mut f, MAX).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(PATH.into()),
    }
}
pub(super) fn change(
    c: &Checkout,
    path: &str,
    before: &str,
    after: &str,
) -> Result<Change, String> {
    let original = read(c, path)?;
    let error = "Supply a unique, exact text match or use an empty match to create a new file.";
    let (text, mode) = match &original {
        Some(file)
            if !before.is_empty() && file.text.matches(before).count() == 1 && before != after =>
        {
            (file.text.replacen(before, after, 1), file.mode.clone())
        }
        None if before.is_empty() => (after.to_owned(), "100644".into()),
        _ => return Err(error.into()),
    };
    if text.len() > MAX || text.contains('\0') {
        return Err(PATH.into());
    }
    Ok(Change {
        path: path.into(),
        before: original,
        after: Content { text, mode },
    })
}

struct Staged<'a> {
    parent: &'a Parent,
    name: String,
    identity: (u64, u64),
}
impl Drop for Staged<'_> {
    fn drop(&mut self) {
        if self
            .parent
            .open(&self.name, false)
            .is_ok_and(|f| identity(&f).ok() == Some(self.identity))
        {
            self.parent.discard(&self.name)
        }
    }
}

pub(super) fn apply(
    c: &Checkout,
    change: &Change,
    authorize: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    let root = Path::new(&c.path);
    let parts = components(&change.path)?;
    let (name, dirs) = parts.split_last().ok_or(PATH)?;
    publish(root, dirs, name, change, MAX, authorize)
}

/// The path comes exclusively from the native save picker. Do not give the
/// renderer a general file-writing command. Existing, non-executable UTF-8
/// files require consent while the original is pinned. No external opener.
pub(crate) fn export_text(
    path: &Path,
    text: &str,
    limit: usize,
    confirm: impl Fn() -> bool,
) -> Result<bool, String> {
    let root = path.parent().ok_or(PATH)?;
    let name = path.file_name().and_then(|n| n.to_str()).ok_or(PATH)?;
    components(name)?;
    let parent = pin(root, &[])?;
    let before = match parent.open(name, false) {
        Ok(mut original) => Some(contents(&mut original, limit)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(_) => return Err(PATH.into()),
    };
    if before.as_ref().is_some_and(|c| c.mode != "100644") {
        return Err(PATH.into());
    }
    let change = Change {
        path: name.into(),
        before,
        after: Content {
            text: text.into(),
            mode: "100644".into(),
        },
    };
    let mut decision = change.before.is_none().then_some(true);
    let result = publish(root, &[], name, &change, limit, || {
        if !parent.matches(&pin(root, &[])?) {
            return Err(CHANGED.into());
        }
        if *decision.get_or_insert_with(&confirm) {
            Ok(())
        } else {
            Err(CHANGED.into())
        }
    });
    if decision == Some(false) {
        return Ok(false);
    }
    result?;
    let mut saved = parent.open(name, false).map_err(|_| CHANGED)?;
    if !parent.matches(&pin(root, &[])?) || contents(&mut saved, limit)? != change.after {
        return Err(CHANGED.into());
    }
    Ok(true)
}

fn publish(
    root: &Path,
    dirs: &[&str],
    name: &str,
    change: &Change,
    limit: usize,
    mut authorize: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    let parent = pin(root, dirs)?;
    let existing = if let Some(expected) = &change.before {
        let mut file = parent.open(name, true).map_err(|_| CHANGED)?;
        if contents(&mut file, limit)? != *expected {
            return Err(CHANGED.into());
        }
        Some(file)
    } else {
        None
    };
    authorize()?;
    let tmp = format!(".uaw-patch-{}", crate::util::new_id());
    let mut file = parent.create(&tmp).map_err(|_| PATH)?;
    let stage = Staged {
        parent: &parent,
        name: tmp,
        identity: identity(&file).map_err(|_| PATH)?,
    };
    file.write_all(change.after.text.as_bytes())
        .map_err(|_| PATH)?;
    #[cfg(unix)]
    if let Some(original) = &existing {
        platform::preserve(original, &file)
            .map_err(|_| "Cannot safely preserve file permissions and security metadata.")?;
    }
    file.sync_all()
        .map_err(|_| "Cannot save the patch. Check disk space and file permissions.")?;
    authorize()?;
    if !parent.matches(&pin(root, dirs)?) {
        return Err(CHANGED.into());
    }
    let mut tmp = parent.open(&stage.name, false).map_err(|_| CHANGED)?;
    if !same(&tmp, &file) || contents(&mut tmp, limit)? != change.after {
        return Err(CHANGED.into());
    }
    if let (Some(original), Some(expected)) = (&existing, &change.before) {
        let mut live = parent.open(name, true).map_err(|_| CHANGED)?;
        if !same(original, &live) || contents(&mut live, limit)? != *expected {
            return Err(CHANGED.into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let a = live.metadata().map_err(|_| CHANGED)?;
            let b = tmp.metadata().map_err(|_| CHANGED)?;
            if (a.uid(), a.gid(), a.mode()) != (b.uid(), b.gid(), b.mode()) {
                return Err(CHANGED.into());
            }
        }
    }
    let replace = existing.is_some();
    #[cfg(windows)]
    {
        // ReplaceFileW requests exclusive access to the replacement. Keep
        // only directory handles and the cleanup guard's volume + file ID.
        drop(tmp);
        drop(file);
        drop(existing);
    }
    parent
        .publish(&stage.name, name, replace)
        .map_err(|_| CHANGED.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, fs};

    fn fixture() -> (tempfile::TempDir, Checkout) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp
            .path()
            .canonicalize()
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let c = Checkout {
            path,
            id: String::new(),
            repository: String::new(),
            branch: None,
            common: String::new(),
            git_dir: String::new(),
            identity: String::new(),
            kind: "primary".into(),
        };
        (temp, c)
    }

    #[test]
    fn artifact_export_checks_exact_bytes_and_overwrites_only_after_confirmation() {
        let (_dir, c) = fixture();
        let path = Path::new(&c.path).join("dashboard.jsx");
        let body = "港\r\n".repeat(8192);
        let max = body.len();
        assert!(export_text(&path, &body, max, || panic!()).unwrap());
        assert_eq!(fs::read(&path).unwrap(), body.as_bytes());
        assert!(!export_text(&path, "denied", max, || false).unwrap());
        assert_eq!(fs::read(&path).unwrap(), body.as_bytes());
        let confirmations = Cell::new(0);
        assert!(export_text(&path, "approved", max, || {
            confirmations.set(confirmations.get() + 1);
            true
        })
        .unwrap());
        assert_eq!(confirmations.get(), 1);
        assert_eq!(fs::read(&path).unwrap(), b"approved");
        assert!(export_text(&path, "replaced", max, || {
            fs::write(&path, "external").unwrap();
            true
        })
        .is_err());
        assert_eq!(fs::read(&path).unwrap(), b"external");
        assert_eq!(fs::read_dir(c.path).unwrap().count(), 1);
    }

    #[test]
    fn refuses_linked_or_oversized_export_destinations() {
        let (_dir, c) = fixture();
        let root = Path::new(&c.path);
        let path = root.join("report.md");
        fs::write(&path, "original").unwrap();
        assert!(export_text(&path, "new", 5, || panic!()).is_err());
        let link = root.join("linked.md");
        fs::hard_link(&path, &link).unwrap();
        assert!(export_text(&link, "new", 1024, || panic!()).is_err());
        #[cfg(unix)]
        {
            let alias = root.join("symlink.md");
            std::os::unix::fs::symlink(&path, &alias).unwrap();
            assert!(export_text(&alias, "new", 1024, || panic!()).is_err());
        }
        assert_eq!(fs::read(&path).unwrap(), b"original");
    }

    #[test]
    fn create_and_replace_inside_a_pinned_subdirectory() {
        let (dir, c) = fixture();
        let folder = dir.path().join("sub");
        fs::create_dir(&folder).unwrap();
        for (before, after) in [("", "new file"), ("new file", "replaced")] {
            let edit = change(&c, "sub/guide", before, after).unwrap();
            apply(&c, &edit, || Ok(())).unwrap();
            assert_eq!(fs::read_to_string(folder.join("guide")).unwrap(), after);
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        }
    }

    #[test]
    fn revocation_preserves_original_and_removes_private_stage() {
        let (dir, c) = fixture();
        let path = dir.path().join("guide");
        fs::write(&path, "old").unwrap();
        let edit = change(&c, "guide", "old", "replacement").unwrap();
        let staged = Cell::new(false);
        assert!(apply(&c, &edit, || if staged.replace(true) {
            Err("revoked".into())
        } else {
            Ok(())
        })
        .is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "old");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn racing_creation_or_modification_is_never_overwritten() {
        let (dir, c) = fixture();
        let path = dir.path().join("guide");
        for before in ["", "prior"] {
            if !before.is_empty() {
                fs::write(&path, before).unwrap()
            }
            let edit = change(&c, "guide", before, "replacement").unwrap();
            let staged = Cell::new(false);
            assert!(apply(&c, &edit, || {
                if staged.replace(true) {
                    fs::write(&path, "external").unwrap()
                }
                Ok(())
            })
            .is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), "external");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    #[cfg(unix)]
    #[test]
    fn atomic_replacement_preserves_mode_and_detects_parent_substitution() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let (dir, c) = fixture();
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).unwrap();
        let path = sub.join("guide");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
        let old = File::open(&path).unwrap();
        let edit = change(&c, "sub/guide", "old", "new").unwrap();
        apply(&c, &edit, || Ok(())).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o750
        );
        assert!(!same(&old, &File::open(&path).unwrap()));
        let edit = change(&c, "sub/guide", "new", "changed").unwrap();
        let staged = Cell::new(false);
        assert!(apply(&c, &edit, || {
            if staged.replace(true) {
                fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap()
            }
            Ok(())
        })
        .is_err());
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let edit = change(&c, "sub/added", "", "more").unwrap();
        let staged = Cell::new(false);
        let moved = dir.path().join("moved");
        let other = tempfile::tempdir().unwrap();
        assert!(apply(&c, &edit, || {
            if staged.replace(true) {
                fs::rename(&sub, &moved).unwrap();
                symlink(other.path(), &sub).unwrap();
            }
            Ok(())
        })
        .is_err());
        assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
        assert_eq!(fs::read_dir(moved).unwrap().count(), 1);
    }
}
