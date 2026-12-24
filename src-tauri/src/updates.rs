//! The renderer can request a check and accept a reviewed version. It cannot
//! choose the endpoint, installer, public key, channel or bytes to install.
use crate::{engine::Engine, strict_json, voice::Microphone};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;
use tauri::{
    ipc::Channel,
    utils::{config::BundleType, platform::bundle_type},
    AppHandle, Manager, State,
};
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::Mutex;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = "https://github.com/cstuncsik/unified-agentic-workspace/releases/download";
const DISABLED: &str = "This build has no active update channel.";
const UNAVAILABLE: &str = "Update unavailable. Check your connection and try again later.";
const INVALID: &str = "Update verification failed. Keep this version and check the release source.";
const BUSY: &str = "Finish chats, imports, terminals and background work. Review pending approvals before updating.";
const RETRY: &str = "Check for updates again before installing.";

fn channel(version: &Version) -> Option<&'static str> {
    if version.major != 1 || !version.build.is_empty() {
        return None;
    }
    if version.pre.is_empty() {
        return Some("stable");
    }
    let n = version.pre.as_str().strip_prefix("rc.")?;
    n.parse::<u32>().ok().map(|_| "preview")
}

fn target() -> Option<&'static str> {
    match (bundle_type()?, std::env::consts::ARCH) {
        (BundleType::App, "aarch64") => Some("darwin-aarch64"),
        (BundleType::App, "x86_64") => Some("darwin-x86_64"),
        (BundleType::Nsis, "x86_64") => Some("windows-x86_64"),
        (BundleType::AppImage, "x86_64") => Some("linux-x86_64-appimage"),
        (BundleType::Deb, "x86_64") => Some("linux-x86_64-deb"),
        _ => None,
    }
}

// A v1 release must never be signed with the key embedded in v0.1.8.
const LEGACY_KEY: &str = "RWTr9V0j/jyU/zAWjiopdKKlHEwl1/w/7LsDNfQlE6Rv0z1gKN3VnkSJ";

fn release_key(encoded: &str) -> Option<PublicKey> {
    let decoded = decode(encoded).ok()?;
    let key = PublicKey::from_base64(decoded.lines().nth(1)?).ok()?;
    (key != PublicKey::from_base64(LEGACY_KEY).ok()?).then_some(key)
}

struct Feed {
    name: &'static str,
    target: &'static str,
    key: PublicKey,
}

impl Feed {
    fn endpoint(&self) -> String {
        format!("{RELEASES}/uaw-v1-{0}/v1-{0}.json", self.name)
    }

    fn configured(app: &AppHandle) -> Option<Self> {
        let name = channel(&Version::parse(VERSION).ok()?)?;
        if cfg!(debug_assertions) || option_env!("UAW_RELEASE_CHANNEL") != Some(name) {
            return None;
        }
        let config = app.config().plugins.0.get("updater")?;
        let key = release_key(config["pubkey"].as_str()?)?;
        Some(Self {
            name,
            target: target()?,
            key,
        })
    }
}

#[derive(Default)]
pub struct Updates {
    pub installing: std::sync::atomic::AtomicBool,
    feed: Option<Feed>,
    pending: Mutex<Option<Update>>,
}

pub fn setup(app: &AppHandle) {
    let feed = Feed::configured(app).filter(|_| {
        app.plugin(tauri_plugin_updater::Builder::new().build())
            .is_ok()
    });
    app.manage(Updates {
        feed,
        ..Default::default()
    });
}

#[derive(Serialize)]
pub struct Build {
    version: &'static str,
    channel: &'static str,
    enabled: bool,
    #[serde(rename = "dataRoot")]
    data_root: String,
}

#[tauri::command]
pub fn update_status(state: State<'_, Updates>, engine: State<'_, Engine>) -> Build {
    Build {
        data_root: engine
            .profile()
            .database()
            .ancestors()
            .nth(2)
            .expect("profile under app data")
            .display()
            .to_string(),
        version: VERSION,
        channel: Version::parse(VERSION)
            .ok()
            .and_then(|v| channel(&v))
            .unwrap_or("development"),
        enabled: state.feed.is_some(),
    }
}

fn decode(value: &str) -> Result<String, &'static str> {
    String::from_utf8(STANDARD.decode(value.trim()).map_err(|_| INVALID)?).map_err(|_| INVALID)
}

fn verify(key: &PublicKey, data: &[u8], signature: &str) -> Result<(), &'static str> {
    let sig = Signature::decode(&decode(signature)?).map_err(|_| INVALID)?;
    key.verify(data, &sig, false).map_err(|_| INVALID)
}

#[derive(Serialize, Clone)]
pub struct Progress {
    received: usize,
    total: Option<u64>,
}

async fn fetch(
    client: &reqwest::Client,
    url: &str,
    limit: usize,
    progress: impl Fn(Progress),
) -> Result<Vec<u8>, &'static str> {
    let mut response = client.get(url).send().await.map_err(|_| UNAVAILABLE)?;
    let total = response.content_length();
    if response.status() != reqwest::StatusCode::OK || total.is_some_and(|n| n > limit as u64) {
        return Err(UNAVAILABLE);
    }
    let mut data = Vec::new();
    let mut next = 0;
    while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
        if chunk.len() > limit - data.len() {
            return Err(INVALID);
        }
        data.extend_from_slice(&chunk);
        if data.len() >= next || total == Some(data.len() as u64) {
            progress(Progress {
                received: data.len(),
                total,
            });
            next = data.len() + 512 * 1024;
        }
    }
    if data.is_empty() || total.is_some_and(|n| n != data.len() as u64) {
        return Err(UNAVAILABLE);
    }
    Ok(data)
}

fn client(seconds: u64) -> Result<reqwest::Client, &'static str> {
    reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(seconds))
        .build()
        .map_err(|_| UNAVAILABLE)
}

// Tauri signatures authenticate the package. Also authenticate the bytes of
// the manifest, including the version, channel, notes and platform mapping.
fn validate(
    feed: &Feed,
    current: &Version,
    bytes: &[u8],
    signature: &str,
) -> Result<Option<Value>, &'static str> {
    verify(&feed.key, bytes, signature)?;
    let manifest = strict_json::parse(bytes).map_err(|_| INVALID)?;
    let version =
        Version::parse(manifest["version"].as_str().ok_or(INVALID)?).map_err(|_| INVALID)?;
    let item = &manifest["platforms"][feed.target];
    let asset = item["url"]
        .as_str()
        .ok_or(INVALID)?
        .strip_prefix(&format!("{RELEASES}/v{version}/"))
        .ok_or(INVALID)?;
    let expected = match feed.target {
        "linux-x86_64-deb" => format!("UAW_{version}_amd64.deb"),
        "linux-x86_64-appimage" => format!("UAW_{version}_amd64.AppImage"),
        "windows-x86_64" => format!("UAW_{version}_x64-setup.exe"),
        "darwin-aarch64" | "darwin-x86_64" => "UAW.app.tar.gz".into(),
        _ => return Err(INVALID),
    };
    if asset != expected
        || item["signature"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
        || manifest["notes"]
            .as_str()
            .is_none_or(|n| n.trim().is_empty())
        || manifest["channel"] != feed.name
        || channel(&version) != Some(feed.name)
        || channel(current) != Some(feed.name)
    {
        return Err(INVALID);
    }
    Ok((version > *current).then_some(manifest))
}

#[derive(Serialize)]
pub struct Offer {
    version: String,
    notes: String,
}

#[tauri::command]
pub async fn check_update(
    app: AppHandle,
    state: State<'_, Updates>,
) -> Result<Option<Offer>, &'static str> {
    let feed = state.feed.as_ref().ok_or(DISABLED)?;
    let mut pending = state.pending.try_lock().map_err(|_| RETRY)?;
    *pending = None;
    let endpoint = feed.endpoint();
    let client = client(15)?;
    let (raw, sig) = tokio::try_join!(fetch(&client, &endpoint, 128 * 1024, |_| {}), async {
        fetch(&client, &format!("{endpoint}.sig"), 4096, |_| {}).await
    })?;
    let Some(manifest) = validate(
        feed,
        &app.package_info().version,
        &raw,
        std::str::from_utf8(&sig).map_err(|_| INVALID)?,
    )?
    else {
        return Ok(None);
    };
    // The plugin creates the platform-specific installer. Refuse a changed
    // response between manifest verification and plugin preparation.
    let update = app
        .updater_builder()
        .endpoints(vec![endpoint.parse().map_err(|_| INVALID)?])
        .map_err(|_| INVALID)?
        .target(feed.target)
        .configure_client(|builder| builder.https_only(true))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| INVALID)?
        .check()
        .await
        .map_err(|_| UNAVAILABLE)?
        .ok_or(RETRY)?;
    let item = &manifest["platforms"][feed.target];
    if update.raw_json != manifest
        || item["url"] != update.download_url.as_str()
        || item["signature"] != update.signature
        || manifest["version"] != update.version
    {
        return Err(INVALID);
    }
    let offer = Offer {
        version: update.version.clone(),
        notes: update.body.clone().ok_or(INVALID)?,
    };
    *pending = Some(update);
    Ok(Some(offer))
}

fn idle(engine: &Engine, mic: &Microphone) -> Result<(), &'static str> {
    let busy: bool = engine
        .connection()
        .map_err(|_| BUSY)?
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM runs WHERE status IN ('pending','streaming'))
            OR EXISTS(SELECT 1 FROM actions WHERE status IN ('approval','running'))
            OR EXISTS(SELECT 1 FROM occurrences WHERE status IN ('waiting','running','approval'))
            OR EXISTS(SELECT 1 FROM file_sources WHERE status='processing')",
            [],
            |r| r.get(0),
        )
        .map_err(|_| BUSY)?;
    if busy || !engine.active.idle() || !engine.agents.idle() || !mic.idle() {
        return Err(BUSY);
    }
    Ok(())
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    state: State<'_, Updates>,
    engine: State<'_, Engine>,
    mic: State<'_, Microphone>,
    version: String,
    progress: Channel<Progress>,
) -> Result<(), &'static str> {
    let feed = state.feed.as_ref().ok_or(DISABLED)?;
    let mut pending = state.pending.try_lock().map_err(|_| RETRY)?;
    let update = pending
        .as_ref()
        .filter(|u| u.version == version)
        .ok_or(RETRY)?;
    idle(&engine, &mic)?;
    let bytes = fetch(
        &client(300)?,
        update.download_url.as_str(),
        512 * 1024 * 1024,
        |event| {
            let _ = progress.send(event);
        },
    )
    .await?;
    verify(&feed.key, &bytes, &update.signature)?;
    let _guard = engine.profile().worker_gate(true).map_err(|_| BUSY)?;
    idle(&engine, &mic)?;
    let update = pending.take().ok_or(RETRY)?;
    state
        .installing
        .store(true, std::sync::atomic::Ordering::Release);
    // NSIS exits the process inside install. Other platforms restart only
    // after the native installer succeeds.
    if update.install(bytes).is_err() {
        state
            .installing
            .store(false, std::sync::atomic::Ordering::Release);
        return Err("Install failed. Check free space and permissions. Verify the app before quitting or restore the previous installer.");
    }
    app.request_restart();
    Ok(())
}

#[cfg(test)]
mod tests;
