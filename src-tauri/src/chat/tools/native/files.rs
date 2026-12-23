use super::{Checkout, CHANGED, MAX};
use serde::Serialize;
use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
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

// Pin each directory and the final file descriptor without following a link.
// A racing rename must never turn a read or truncate into a symlink traversal.
#[cfg(unix)]
fn open(root: &Path, parts: &[&str], write: bool, create: bool) -> std::io::Result<File> {
    use std::{
        ffi::CString,
        os::fd::{AsRawFd, FromRawFd},
        os::unix::fs::OpenOptionsExt,
    };
    let mut current = File::options()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(root)?;
    for (index, part) in parts.iter().enumerate() {
        let leaf = index + 1 == parts.len();
        let flags = if !leaf {
            libc::O_RDONLY | libc::O_DIRECTORY
        } else if create {
            libc::O_RDWR | libc::O_CREAT | libc::O_EXCL
        } else if write {
            libc::O_RDWR
        } else {
            libc::O_RDONLY
        };
        let name = CString::new(*part)?;
        // SAFETY: the directory and the NUL-terminated component outlive
        // openat. Only successful, newly owned descriptors become Files.
        let fd = unsafe {
            libc::openat(
                current.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
                0o644 as libc::c_int,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        current = unsafe { File::from_raw_fd(fd) };
    }
    Ok(current)
}
#[cfg(windows)]
fn open(root: &Path, parts: &[&str], write: bool, create: bool) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    let path = parts.iter().fold(root.to_path_buf(), |p, s| p.join(s));
    File::options()
        .read(true)
        .write(write)
        .create_new(create)
        .custom_flags(0x00200000) // FILE_FLAG_OPEN_REPARSE_POINT
        .open(path)
}

fn validate(root: &Path, parts: &[&str]) -> Result<(), String> {
    let mut dir = root.to_owned();
    for part in &parts[..parts.len() - 1] {
        dir.push(part);
        let info = fs::symlink_metadata(&dir).map_err(|_| PATH)?;
        if !info.is_dir() || dir.join(".git").try_exists().map_err(|_| PATH)? {
            return Err(PATH.into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if info.file_attributes() & 0x400 != 0 {
                return Err(PATH.into());
            }
        }
    }
    if !dir.canonicalize().is_ok_and(|d| d.starts_with(root)) {
        return Err(PATH.into());
    }
    Ok(())
}

fn contents(file: &mut File) -> Result<Content, String> {
    let meta = file.metadata().map_err(|_| PATH)?;
    if !meta.is_file() || meta.len() > MAX as u64 {
        return Err(PATH.into());
    }
    #[cfg(unix)]
    let executable = {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(PATH.into());
        }
        meta.mode() & 0o100 != 0
    };
    #[cfg(windows)]
    let executable = {
        use std::os::windows::fs::MetadataExt;
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the live handle and the output buffer are valid for the call.
        if meta.file_attributes() & 0x400 != 0
            || unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
            || info.nNumberOfLinks != 1
        {
            return Err(PATH.into());
        }
        false
    };
    let mut text = String::new();
    file.take(MAX as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|_| PATH)?;
    if text.contains('\0') || text.len() > MAX {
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
    validate(root, &parts)?;
    match open(root, &parts, false, false) {
        Ok(mut f) => contents(&mut f).map(Some),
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

pub(super) fn apply(
    c: &Checkout,
    change: &Change,
    authorize: impl Fn() -> Result<(), String>,
) -> Result<(), String> {
    let root = Path::new(&c.path);
    let parts = components(&change.path)?;
    validate(root, &parts)?;
    authorize()?;
    let mut f = open(root, &parts, true, change.before.is_none()).map_err(|_| CHANGED)?;
    if let Some(expected) = &change.before {
        if &contents(&mut f)? != expected {
            return Err(CHANGED.into());
        }
        f.rewind().map_err(|_| PATH)?;
        authorize()?;
    }
    f.write_all(change.after.text.as_bytes())
        .and_then(|_| f.set_len(change.after.text.len() as u64))
        .and_then(|_| f.sync_all())
        .map_err(|_| "The write did not finish. Check the file before continuing.".into())
}
