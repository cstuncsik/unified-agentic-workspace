//! Profile-scoped chat identities. Keychain references never cross IPC and
//! identity changes invalidate stale requests, including in-flight discovery.

mod discovery;

use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::engine::{Engine, KeyStore, KeyStoreError};
use crate::util::new_id;

const DATABASE: &str = "Couldn’t access provider accounts. Reopen the app and try again.";
const STALE: &str = "This account changed or was removed. Check the destination and try again.";
const MISSING_KEY: &str = "API key missing. Enter a replacement in Settings.";
const REUSE: &str = "Confirm reuse of the stored key at the new endpoint. Leave the key field blank and save again, or enter a different key.";
const MODEL_ID: &str = "Use model IDs up to 512 bytes, without control characters.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Provider {
    Anthropic,
    OpenAi,
    Ollama,
    LmStudio,
    Compatible,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub name: String,
    pub provider: Provider,
    pub endpoint: String,
    pub revision: i64,
    pub has_key: bool,
    pub manual_models: Vec<String>,
    pub models: Vec<String>,
}

// Input only. Deliberately neither Debug nor Serialize.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInput {
    pub id: Option<String>,
    pub revision: Option<i64>,
    pub name: String,
    pub provider: Provider,
    pub endpoint: String,
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_key: bool,
    pub reuse_key_at: Option<String>,
    #[serde(default)]
    pub manual_models: Vec<String>,
}

fn normalize_endpoint(value: &str) -> Result<String, String> {
    let invalid = "Enter a base URL without credentials, query parameters or fragments.";
    let url = Url::parse(value.trim()).map_err(|_| invalid)?;
    if url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || value.len() > 2048
        || value.chars().any(char::is_control)
    {
        return Err(invalid.into());
    }
    let local = match url.host() {
        Some(url::Host::Domain(domain)) => domain == "localhost" || domain.ends_with(".local"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback() || ip.is_private(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback() || ip.is_unique_local(),
        _ => false,
    };
    if url.scheme() != "https" && !(url.scheme() == "http" && local) {
        return Err("Use HTTPS, or HTTP on localhost or a private network.".into());
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

pub(crate) fn valid_model(id: &str) -> bool {
    !id.is_empty() && id.len() <= 512 && id.trim() == id && !id.chars().any(char::is_control)
}

fn key_error(e: KeyStoreError) -> String {
    match e {
        KeyStoreError::NoBackend => "Unlock or enable your OS keychain and try again.",
        KeyStoreError::Failure => "Couldn’t access the API key. Check your OS keychain.",
    }
    .into()
}

pub(crate) fn read_key(store: &dyn KeyStore, key_ref: &str) -> Result<String, String> {
    store
        .get(key_ref)
        .map_err(key_error)?
        .filter(|s| !s.is_empty())
        .ok_or_else(|| MISSING_KEY.into())
}

struct Stored {
    account: Account,
    key_ref: Option<String>,
}

fn from_row(row: &Row) -> rusqlite::Result<Stored> {
    let key_ref: Option<String> = row.get("key_ref")?;
    let provider = serde_json::from_value(serde_json::Value::String(row.get("provider")?))
        .map_err(|_| rusqlite::Error::InvalidQuery)?;
    let decode = |column: &str| {
        serde_json::from_str::<Vec<String>>(&row.get::<_, String>(column)?)
            .map_err(|_| rusqlite::Error::InvalidQuery)
    };
    let manual_models = decode("manual_models")?;
    let mut models = decode("discovered_models")?;
    models.extend(manual_models.iter().cloned());
    models.sort();
    models.dedup();
    Ok(Stored {
        account: Account {
            id: row.get("id")?,
            name: row.get("name")?,
            provider,
            endpoint: row.get("endpoint")?,
            revision: row.get("revision")?,
            has_key: key_ref.is_some(),
            models,
            manual_models,
        },
        key_ref,
    })
}

fn stored(db: &Connection, id: &str) -> Result<Stored, String> {
    db.query_row("SELECT * FROM accounts WHERE id=?1", [id], from_row)
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => STALE.into(),
            _ => DATABASE.into(),
        })
}

pub(crate) fn get(db: &Connection, id: &str) -> Result<Account, String> {
    Ok(stored(db, id)?.account)
}

// Adapt the legacy insert/rollback pattern to rotation and removal. The caller
// serializes account writers, but never holds SQLite across keychain I/O.
pub(crate) fn replace_key<T>(
    store: &dyn KeyStore,
    previous: Option<&str>,
    key: Option<&str>,
    can_reuse: bool,
    commit: impl FnOnce(Option<&str>) -> Result<T, String>,
) -> Result<T, String> {
    let old = previous
        .map(|r| store.get(r))
        .transpose()
        .map_err(key_error)?
        .flatten();
    let fresh = if let Some(secret) = key {
        // Retyping or autofilling the old key must not bypass host review.
        if !can_reuse && old.as_deref() == Some(secret) {
            return Err(REUSE.into());
        }
        let id = new_id();
        store.set(&id, secret).map_err(key_error)?;
        Some(id)
    } else {
        None
    };
    let result = (|| {
        if let Some(r) = previous {
            store.delete(r).map_err(key_error)?;
        }
        commit(fresh.as_deref())
    })();
    if result.is_err() {
        if let Some(r) = fresh {
            let _ = store.delete(&r);
        }
        if let (Some(r), Some(value)) = (previous, old) {
            store.set(r, &value).map_err(key_error)?;
        }
    }
    result
}

impl Engine {
    pub(crate) fn list_accounts(&self) -> Result<Vec<Account>, String> {
        let db = self.db.lock().map_err(|_| DATABASE)?;
        let mut query = db
            .prepare("SELECT * FROM accounts ORDER BY rowid")
            .map_err(|_| DATABASE)?;
        let accounts = query
            .query_map([], from_row)
            .map_err(|_| DATABASE)?
            .map(|r| r.map(|s| s.account).map_err(|_| DATABASE.into()))
            .collect();
        accounts
    }

    fn current_account(&self, id: &str, revision: i64) -> Result<Stored, String> {
        let db = self.db.lock().map_err(|_| DATABASE)?;
        let stored = stored(&db, id)?;
        if stored.account.revision != revision {
            return Err(STALE.into());
        }
        Ok(stored)
    }

    pub(crate) fn read_credential(&self, key_ref: &str) -> Result<String, String> {
        // The ordinary keyring backend explicitly calls Unlock on Linux.
        // Background work must fail visibly instead of triggering that UI.
        #[cfg(target_os = "linux")]
        if self.headless() && !self.profile().is_isolated() {
            use secret_service::{blocking::SecretService, EncryptionType};
            let locked = "Unlock your OS keychain and retry the automation.";
            let service = SecretService::connect(EncryptionType::Dh).map_err(|_| locked)?;
            let found = service
                .search_items(std::collections::HashMap::from([
                    ("service", crate::engine::KEYCHAIN_SERVICE),
                    ("username", key_ref),
                    ("target", "default"),
                ]))
                .map_err(|_| locked)?;
            if !found.locked.is_empty() || found.unlocked.len() != 1 {
                return Err(locked.into());
            }
            let secret = found.unlocked[0].get_secret().map_err(|_| locked)?;
            return String::from_utf8(secret)
                .ok()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| locked.into());
        }
        read_key(self.profile().keystore().as_ref(), key_ref)
    }

    pub(crate) fn credential(&self, account: &Account) -> Result<Option<String>, String> {
        let _guard = self.accounts_lock.lock().map_err(|_| DATABASE)?;
        let current = self.current_account(&account.id, account.revision)?;
        if current.account.endpoint != account.endpoint
            || current.account.provider != account.provider
        {
            return Err(STALE.into());
        }
        let Some(key_ref) = current.key_ref else {
            return Ok(None);
        };
        self.read_credential(&key_ref).map(Some)
    }

    pub(crate) fn save_account(&self, input: AccountInput) -> Result<Account, String> {
        let name = input.name.trim();
        let endpoint = normalize_endpoint(&input.endpoint)?;
        let key = input
            .api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
            return Err("Enter an account name of 1–100 characters.".into());
        }
        if input.manual_models.len() > 100 || !input.manual_models.iter().all(|m| valid_model(m)) {
            return Err(MODEL_ID.into());
        }
        if let Some(secret) = key {
            if input.clear_key
                || secret.len() > 4096
                || !secret.bytes().all(|c| c.is_ascii_graphic())
            {
                return Err("Enter an API key of up to 4,096 characters without spaces.".into());
            }
            if name.contains(secret)
                || endpoint.contains(secret)
                || input.manual_models.iter().any(|id| id.contains(secret))
            {
                return Err("Keep the API key in the key field only.".into());
            }
        }
        let _guard = self.accounts_lock.lock().map_err(|_| DATABASE)?;
        let existing = match (&input.id, input.revision) {
            (Some(id), Some(revision)) => Some(self.current_account(id, revision)?),
            (None, None) => None,
            _ => return Err(STALE.into()),
        };
        let previous = existing.as_ref().and_then(|s| s.key_ref.as_deref());
        let replacing = key.is_some() || input.clear_key;
        if matches!(input.provider, Provider::Anthropic | Provider::OpenAi)
            && key.is_none()
            && (previous.is_none() || input.clear_key)
        {
            return Err("An API key is required for this provider.".into());
        }
        if existing
            .as_ref()
            .is_some_and(|s| s.account.provider != input.provider)
        {
            return Err("Add a separate account to change providers.".into());
        }
        let moved = existing
            .as_ref()
            .is_some_and(|s| s.account.endpoint != endpoint);
        let approved = input
            .reuse_key_at
            .as_deref()
            .map(normalize_endpoint)
            .transpose()?;
        let can_reuse = !moved || approved.as_deref() == Some(endpoint.as_str());
        if !can_reuse && previous.is_some() && !replacing {
            return Err(REUSE.into());
        }
        let invalidate = replacing || moved;
        let provider = serde_json::to_value(input.provider).map_err(|_| DATABASE)?;
        let manual = serde_json::to_string(&input.manual_models).map_err(|_| DATABASE)?;
        let id = input.id.unwrap_or_else(new_id);
        // The review identifies an account by name at its destination.
        // Reject ambiguous labels before any keychain write.
        let duplicate: bool = self
            .db
            .lock()
            .map_err(|_| DATABASE)?
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM accounts WHERE id<>?1 AND provider=?2
             AND endpoint=?3 AND name=?4 COLLATE NOCASE)",
                params![id, provider.as_str(), endpoint, name],
                |row| row.get(0),
            )
            .map_err(|_| DATABASE)?;
        if duplicate {
            return Err("Use a distinct account name for this provider and endpoint.".into());
        }
        let commit = |key_ref: Option<&str>| {
            let mut db = self.db.lock().map_err(|_| DATABASE)?;
            let tx = db.transaction().map_err(|_| DATABASE)?;
            let changed = if let Some(revision) = input.revision {
                tx.execute(
                    "UPDATE accounts SET name=?2,endpoint=?3,key_ref=?4,manual_models=?5,
                        revision=revision+1,discovered_models=CASE WHEN ?6 THEN '[]' ELSE discovered_models END
                     WHERE id=?1 AND revision=?7",
                    params![id, name, endpoint, key_ref, manual, invalidate, revision],
                )
            } else {
                tx.execute(
                    "INSERT INTO accounts (id,name,endpoint,key_ref,manual_models,provider,revision)
                     VALUES (?1,?2,?3,?4,?5,?6,1)",
                    params![id, name, endpoint, key_ref, manual, provider.as_str()],
                )
            }.map_err(|_| DATABASE)?;
            if changed != 1 {
                return Err(STALE.into());
            }
            let account = get(&tx, &id)?;
            tx.commit().map_err(|_| DATABASE)?;
            Ok(account)
        };
        if replacing {
            replace_key(
                self.profile().keystore().as_ref(),
                previous,
                key,
                can_reuse,
                commit,
            )
        } else {
            commit(previous)
        }
    }

    pub(crate) fn remove_account(&self, id: &str, revision: i64) -> Result<(), String> {
        let _guard = self.accounts_lock.lock().map_err(|_| DATABASE)?;
        let existing = self.current_account(id, revision)?;
        let remove = |_: Option<&str>| {
            let db = self.db.lock().map_err(|_| DATABASE)?;
            let changed = db
                .execute(
                    "DELETE FROM accounts WHERE id=?1 AND revision=?2",
                    params![id, revision],
                )
                .map_err(|_| DATABASE)?;
            if changed != 1 {
                return Err(STALE.into());
            }
            Ok(())
        };
        if let Some(previous) = existing.key_ref.as_deref() {
            replace_key(
                self.profile().keystore().as_ref(),
                Some(previous),
                None,
                false,
                remove,
            )
        } else {
            remove(None)
        }
    }
}

#[cfg(test)]
mod tests;
