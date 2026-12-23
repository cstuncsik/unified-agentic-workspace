//! The executable and its arguments are trusted user configuration. Tool
//! arguments are data for JSON-RPC, never part of a command or environment.
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path, sync::LazyLock};
use url::{Host, Url};

const CREDENTIAL: &str =
    "Keep credentials in the key field only. Map a secret environment variable for stdio.";
const REMOTE: &str =
    "Use an HTTPS endpoint or loopback HTTP without credentials, queries or fragments.";
const LOCAL: &str =
    "Use the absolute path of a trusted executable and separate, literal arguments.";
const UNREADABLE: &str =
    "Could not verify the local MCP executable. Check its path and permissions.";

// Do not keep conventional credential fields in plain configuration. Arbitrary
// free text cannot reliably be identified as secret, so the UI also warns users.
static SECRET_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[-_])(?:api[_-]?key|key|secret|token|password|passwd|bearer|authorization|credentials?)(?:$|[-_=:\s])").unwrap()
});
static CREDENTIAL_TEXT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(?:-----BEGIN [A-Z ]*PRIVATE KEY|<think(?:ing)?>|\b(?:bearer\s+\S+|(?:api[_-]?key|password|passwd|(?:access[_-]?|refresh[_-]?)?token|secret|authorization|cookie)["']?\s*[:=]\s*\S+|sk-[a-z0-9_-]{10,}|gh[pousr]_[a-z0-9_]{10,}|github_pat_[a-z0-9_]{12,}|https?://[^/\s]*@))"#).unwrap()
});

pub(super) fn bidi(c: char) -> bool {
    matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{206f}')
}

pub(crate) fn validate_agent_args(bin: Option<&str>, args: &[String]) -> Result<(), String> {
    if bin
        .into_iter()
        .chain(args.iter().map(String::as_str))
        .any(|value| {
            value.chars().any(control)
                || SECRET_NAME.is_match(value.trim())
                || CREDENTIAL_TEXT.is_match(value)
        })
    {
        return Err(
            "Remove credentials and hidden control characters from the agent settings.".into(),
        );
    }
    Ok(())
}

fn control(c: char) -> bool {
    c.is_control() || bidi(c)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Server {
    pub endpoint: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub secret_env: Option<String>,
}

fn env_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.as_bytes()[0].is_ascii_digit()
        && name.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric())
}

// Keep the historical MCP digest stable while letting commands and agents
// bind literal file arguments relative to their actual working directory.
pub(crate) fn hash_launch(
    hash: &mut Sha256,
    program: &str,
    args: &[String],
    cwd: &Path,
) -> Result<(), String> {
    let mut remaining = 512 * 1024 * 1024;
    for name in std::iter::once(program).chain(args.iter().map(String::as_str)) {
        let path = cwd.join(name);
        let meta = match path.metadata() {
            Ok(meta) if meta.is_file() => meta,
            _ if name != program => continue,
            _ => return Err(UNREADABLE.to_owned()),
        };
        if meta.len() > remaining {
            return Err("Local MCP files exceed 512 MiB.".into());
        }
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK);
        }
        let mut file = options.open(&path).map_err(|_| UNREADABLE)?;
        hash.update(
            path.canonicalize()
                .map_err(|_| UNREADABLE)?
                .as_os_str()
                .as_encoded_bytes(),
        );
        hash.update(meta.len().to_le_bytes());
        if std::io::copy(
            &mut std::io::Read::take(&mut file, meta.len() + 1),
            &mut *hash,
        )
        .map_err(|_| UNREADABLE)?
            != meta.len()
        {
            return Err(UNREADABLE.into());
        }
        remaining -= meta.len();
    }
    Ok(())
}

impl Server {
    pub fn stdio(&self) -> bool {
        Path::new(&self.endpoint).is_absolute()
    }

    pub fn validate(&self) -> Result<(), String> {
        let endpoint = &self.endpoint;
        if endpoint.len() > 4096 || endpoint.trim() != endpoint || endpoint.chars().any(control) {
            return Err("Check the MCP server address or executable path.".into());
        }
        if CREDENTIAL_TEXT.is_match(endpoint) {
            return Err(CREDENTIAL.into());
        }
        if !self.stdio() {
            if !self.args.is_empty() || !self.env.is_empty() || self.secret_env.is_some() {
                return Err(
                    "Only local stdio servers can use arguments or environment variables.".into(),
                );
            }
            let url = Url::parse(endpoint).map_err(|_| REMOTE)?;
            let local = match url.host() {
                Some(Host::Domain("localhost")) => true,
                Some(Host::Ipv4(ip)) => ip.is_loopback(),
                Some(Host::Ipv6(ip)) => ip.is_loopback(),
                _ => false,
            };
            if !matches!(url.scheme(), "https" | "http")
                || !(endpoint.starts_with("https://") || endpoint.starts_with("http://"))
                || (url.scheme() == "http" && !local)
                || url.host().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
                || endpoint.contains(['\\', ' ', '@'])
            {
                return Err(REMOTE.into());
            }
            return Ok(());
        }
        // Never invoke Windows batch files (their arguments go through cmd.exe).
        if cfg!(windows)
            && (endpoint.starts_with(['\\', '/'])
                || !endpoint.to_ascii_lowercase().ends_with(".exe"))
        {
            return Err("Choose a local .exe file on this computer.".into());
        }
        if self.args.len() > 64
            || self.env.len() > 32
            || self
                .args
                .iter()
                .chain(self.env.values())
                .any(|v| v.chars().any(control) || v.len() > 4096)
            || self
                .args
                .iter()
                .chain(self.env.values())
                .map(String::len)
                .sum::<usize>()
                > 32 * 1024
        {
            return Err(LOCAL.into());
        }
        if self
            .args
            .iter()
            .any(|arg| SECRET_NAME.is_match(arg) || CREDENTIAL_TEXT.is_match(arg))
            || self
                .env
                .iter()
                .any(|(k, v)| SECRET_NAME.is_match(k) || CREDENTIAL_TEXT.is_match(v))
        {
            return Err(CREDENTIAL.into());
        }
        let mut names = std::collections::HashSet::new();
        for name in self.env.keys().chain(&self.secret_env) {
            if !env_name(name) || !names.insert(name.to_ascii_uppercase()) {
                return Err(
                    "Choose distinct environment names using letters, digits and underscores."
                        .into(),
                );
            }
        }
        Ok(())
    }

    pub(crate) fn check_key(&self, key: Option<&str>) -> Result<(), String> {
        if self.stdio() && self.secret_env.is_some() != key.is_some() {
            return Err(
                "Specify both the key and the secret environment name, or leave both blank.".into(),
            );
        }
        if let Some(secret) = key {
            if secret.is_empty()
                || secret.len() > 4096
                || !secret.bytes().all(|b| b.is_ascii_graphic())
                || self.endpoint.contains(secret)
                || self
                    .args
                    .iter()
                    .chain(self.env.keys())
                    .chain(self.env.values())
                    .chain(&self.secret_env)
                    .any(|s| s.contains(secret))
            {
                return Err(CREDENTIAL.into());
            }
        }
        Ok(())
    }

    /// Saving trust pins the launch without starting a process. This reads the
    /// executable and file arguments, so call it outside locks on a worker.
    pub(crate) fn pin(&self) -> Result<super::Discovery, String> {
        self.validate()?;
        let mut hash = Sha256::new();
        hash.update(serde_json::to_vec(self).map_err(|_| UNREADABLE)?);
        if self.stdio() {
            let cwd = Path::new(&self.endpoint).parent().ok_or(UNREADABLE)?;
            hash_launch(&mut hash, &self.endpoint, &self.args, cwd)?;
        }
        Ok(super::Discovery {
            launch: format!("{:x}", hash.finalize()),
            identity: String::new(),
            protocol: String::new(),
            tools: Vec::new(),
        })
    }

    pub(super) async fn launch_id(&self) -> Result<String, String> {
        if !self.stdio() {
            return self.pin().map(|pin| pin.launch);
        }
        let server = self.clone();
        tokio::task::spawn_blocking(move || server.pin().map(|pin| pin.launch))
            .await
            .map_err(|_| UNREADABLE)?
    }
}

pub(crate) fn redacted(mut text: String, key: Option<&str>, session: Option<&str>) -> String {
    for secret in [key, session].into_iter().flatten() {
        if secret.contains(['"', '\\']) {
            let escaped = secret.replace('\\', "\\\\").replace('"', "\\\"");
            text = text.replace(&escaped, "[redacted]");
        }
        text = text.replace(secret, "[redacted]");
    }
    if CREDENTIAL_TEXT.is_match(&text) {
        // A token can contain spaces or quotes. Do not attempt to guess its end.
        return "[redacted credential in MCP output]".into();
    }
    text.replace(bidi, "[direction control]")
}
