//! Only the selected account, an opaque session id and reviewed text cross
//! the webview boundary. There is no file picker, audio store or fallback.
mod capture;

use std::sync::Mutex;
use std::time::Duration;

use reqwest::{multipart, Method};
use serde::{Deserialize, Serialize};
use tauri::{ipc::Channel, State};
use tokio::sync::watch;

use crate::accounts::{self, Account, Provider};
use crate::desktop::preferences;
use crate::engine::Engine;
use crate::{providers, strict_json, util};

const STALE: &str = "Transcription settings changed. Review the account and model in Settings.";
const CANCELLED: &str = "Recording discarded.";
const OFFLINE: &str = "Couldn’t reach the transcription service. Check the server and endpoint.";
const INVALID: &str = "No usable transcript returned. Check your microphone and model.";

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Destination {
    account_id: String,
    revision: i64,
    model: String,
}

impl Destination {
    pub fn account(&self, engine: &Engine) -> Result<Account, String> {
        let db = engine.connection()?;
        let account = accounts::get(&db, &self.account_id)?;
        if account.revision != self.revision
            || !matches!(account.provider, Provider::OpenAi | Provider::Compatible)
        {
            return Err(STALE.into());
        }
        if !accounts::valid_model(&self.model) {
            return Err("Enter a transcription model ID of up to 512 bytes.".into());
        }
        Ok(account)
    }

    fn check(&self, engine: &Engine) -> Result<Account, String> {
        if preferences(engine)?.voice.as_ref() != Some(self) {
            return Err(STALE.into());
        }
        self.account(engine)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Control {
    Waiting,
    Recording,
    Transcribe,
    Discard,
}

struct Session {
    id: String,
    target: Destination,
    control: watch::Sender<Control>,
}

#[derive(Default)]
pub struct Microphone(Mutex<Option<Session>>);

impl Microphone {
    pub(crate) fn idle(&self) -> bool {
        self.0.lock().is_ok_and(|data| data.is_none())
    }

    pub fn cancel(&self) {
        if let Ok(mut slot) = self.0.lock() {
            if let Some(session) = slot.take() {
                session.control.send_replace(Control::Discard);
            }
        }
    }

    fn prepare(&self, target: Destination) -> Result<String, String> {
        let mut slot = self.0.lock().map_err(|_| CANCELLED)?;
        if slot.is_some() {
            return Err("Close the existing recording before starting a new one.".into());
        }
        let id = util::new_id();
        *slot = Some(Session {
            id: id.clone(),
            target,
            control: watch::channel(Control::Waiting).0,
        });
        Ok(id)
    }

    fn record(&self, id: &str) -> Result<(Destination, watch::Receiver<Control>), String> {
        let slot = self.0.lock().map_err(|_| CANCELLED)?;
        let session = slot.as_ref().filter(|s| s.id == id).ok_or(CANCELLED)?;
        if *session.control.borrow() != Control::Waiting {
            return Err(CANCELLED.into());
        }
        session.control.send_replace(Control::Recording);
        Ok((session.target.clone(), session.control.subscribe()))
    }

    fn end(&self, id: &str, transcribe: bool) -> Result<(), String> {
        let mut slot = self.0.lock().map_err(|_| CANCELLED)?;
        let session = slot.as_ref().filter(|s| s.id == id).ok_or(CANCELLED)?;
        if !transcribe {
            session.control.send_replace(Control::Discard);
            *slot = None;
        } else if *session.control.borrow() == Control::Recording {
            session.control.send_replace(Control::Transcribe);
        } else {
            return Err(CANCELLED.into());
        }
        Ok(())
    }
}

#[tauri::command]
pub async fn prepare_dictation(
    mic: State<'_, Microphone>,
    engine: State<'_, Engine>,
    target: Destination,
    endpoint: String,
) -> Result<String, String> {
    if target.check(&engine)?.endpoint != endpoint {
        return Err(STALE.into());
    }
    mic.prepare(target)
}

#[tauri::command]
pub async fn record_dictation(
    mic: State<'_, Microphone>,
    engine: State<'_, Engine>,
    id: String,
    started: Channel<()>,
) -> Result<String, String> {
    let (target, control) = mic.record(&id)?;
    let result = dictate(&engine, target, control, started).await;
    mic.end(&id, false)?;
    result
}

#[tauri::command]
pub fn end_dictation(
    mic: State<'_, Microphone>,
    id: String,
    transcribe: bool,
) -> Result<(), String> {
    mic.end(&id, transcribe)
}

async fn dictate(
    engine: &Engine,
    target: Destination,
    mut control: watch::Receiver<Control>,
    started: Channel<()>,
) -> Result<String, String> {
    let profile = engine.profile().clone();
    let signal = control.clone();
    let wav = tokio::task::spawn_blocking(move || capture::record(profile, signal, started))
        .await
        .map_err(|_| "The microphone stopped unexpectedly.")??;
    let account = target.check(engine)?;
    let key = engine.credential(&account)?;
    target.check(engine)?;
    // Cancellation can arrive during credential lookup or while waiting for
    // a response. Dropping the future closes the request without replay.
    tokio::select! {
        biased;
        _ = control.wait_for(|c| *c != Control::Transcribe) => Err(CANCELLED.into()),
        response = tokio::time::timeout(
            Duration::from_secs(60),
            transcribe(&account, key.as_deref(), target.model.clone(), wav),
        ) => {
            target.check(engine)?;
            response.map_err(|_| OFFLINE)?
        }
    }
}

async fn transcribe(
    account: &Account,
    key: Option<&str>,
    model: String,
    wav: Vec<u8>,
) -> Result<String, String> {
    let audio = multipart::Part::bytes(wav)
        .file_name("dictation.wav")
        .mime_str("audio/wav")
        .map_err(|_| INVALID)?;
    let response = providers::request(account, key, Method::POST, "audio/transcriptions")?
        .multipart(
            multipart::Form::new()
                .text("model", model)
                .part("file", audio),
        )
        .send()
        .await
        .map_err(|_| OFFLINE)?;
    let mut response = providers::check_status(response)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| OFFLINE)? {
        if bytes.len() + chunk.len() > 256 * 1024 {
            return Err(INVALID.into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let data = strict_json::parse(&bytes).map_err(|_| INVALID)?;
    let text = data["text"].as_str().ok_or(INVALID)?.trim();
    if text.is_empty() || text.len() > 128 * 1024 || key.is_some_and(|k| text.contains(k)) {
        return Err(INVALID.into());
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Profile;

    fn target() -> Destination {
        Destination {
            account_id: "speech".into(),
            revision: 1,
            model: "voice-model".into(),
        }
    }

    #[test]
    fn a_stale_stop_cannot_approve_another_recording() {
        let mic = Microphone::default();
        let first = mic.prepare(target()).unwrap();
        let (_, signal) = mic.record(&first).unwrap();
        assert!(mic.record(&first).is_err());
        mic.cancel();
        assert!(*signal.borrow() == Control::Discard);
        let second = mic.prepare(target()).unwrap();
        assert!(mic.end(&first, true).is_err());
        assert!(mic.end(&second, true).is_err());
        let (_, signal) = mic.record(&second).unwrap();
        mic.end(&second, true).unwrap();
        assert!(*signal.borrow() == Control::Transcribe);
        assert!(mic.end(&second, true).is_err());
        mic.end(&second, false).unwrap();
        assert!(*signal.borrow() == Control::Discard);
    }

    #[tokio::test]
    async fn sends_only_explicit_audio_and_model_and_rejects_changed_accounts() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap();
        let (endpoint, request) = providers::fixture(200, r#"{"text":" Revised prompt "}"#);
        let mut account = engine.save_account(serde_json::from_value(serde_json::json!({
            "name":"Speech", "endpoint":endpoint, "provider":"compatible", "apiKey":"speech-secret"
        })).unwrap()).unwrap();
        let mut voice = target();
        voice.account_id = account.id.clone();
        let key = engine.credential(&voice.account(&engine).unwrap()).unwrap();
        let prompt = transcribe(
            &account,
            key.as_deref(),
            voice.model.clone(),
            b"synthetic".to_vec(),
        )
        .await
        .unwrap();
        assert_eq!(prompt, "Revised prompt");
        let sent = request.join().unwrap();
        assert!(sent.starts_with("POST /v1/audio/transcriptions "));
        assert!(sent.contains("Bearer speech-secret"));
        assert!(sent.contains("name=\"model\"") && sent.contains("voice-model"));
        assert!(sent.contains("synthetic") && !sent.contains("messages"));
        assert!(voice.check(&engine).is_err());
        engine.remove_account(&account.id, 1).unwrap();
        assert!(voice.account(&engine).is_err());
        for (status, body) in [
            (307, "{}"),
            (200, r#"{"text":"speech-secret"}"#),
            (401, "speech-secret"),
            (200, r#"{"text":"a","text":"b"}"#),
        ] {
            let (endpoint, request) = providers::fixture(status, body);
            account.endpoint = endpoint;
            let error = transcribe(&account, key.as_deref(), voice.model.clone(), vec![])
                .await
                .unwrap_err();
            assert!(!error.contains("speech-secret"));
            request.join().unwrap();
        }
    }
}
