//! A connection test is a user-initiated read of the model catalog. It
//! performs no inference, even when the server doesn't support discovery.

use std::time::Duration;

use reqwest::Method;
use rusqlite::params;
use serde::Deserialize;

use super::{get, valid_model, Account, Engine, Provider, DATABASE, STALE};
use crate::providers;

const CONNECTION: &str = "Couldn’t reach the provider. Check the server and base URL.";
const INVALID: &str = "Couldn’t read this model list. Enter a model ID manually.";
const LARGE: &str = "Model list too large. Enter a model ID manually.";

#[derive(Deserialize)]
struct Catalog {
    data: Vec<Model>,
    #[serde(default)]
    has_more: bool,
    last_id: Option<String>,
}

#[derive(Deserialize)]
struct Model {
    id: String,
}

async fn discover(account: &Account, key: Option<&str>) -> Result<Vec<String>, String> {
    let mut path = "models".to_owned();
    let mut models = Vec::new();
    for _ in 0..16 {
        let response = providers::request(account, key, Method::GET, &path)?
            .send()
            .await
            .map_err(|_| CONNECTION)?;
        let mut response = providers::check_status(response)?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| CONNECTION)? {
            if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
                return Err(LARGE.into());
            }
            bytes.extend_from_slice(&chunk);
        }
        let page: Catalog = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        if models.len() + page.data.len() > 10_000 {
            return Err(LARGE.into());
        }
        for model in page.data {
            if !valid_model(&model.id) || key.is_some_and(|secret| model.id.contains(secret)) {
                return Err(INVALID.into());
            }
            models.push(model.id);
        }
        if !page.has_more || account.provider != Provider::Anthropic {
            return Ok(models);
        }
        let cursor = page
            .last_id
            .as_deref()
            .filter(|id| valid_model(id))
            .ok_or(INVALID)?;
        let encoded: String = url::form_urlencoded::byte_serialize(cursor.as_bytes()).collect();
        path = format!("models?after_id={encoded}");
    }
    Err(LARGE.into())
}

impl Engine {
    pub(crate) async fn refresh_models(&self, id: &str, revision: i64) -> Result<Account, String> {
        let account = self.current_account(id, revision)?.account;
        let key = self.credential(&account)?;
        let models =
            tokio::time::timeout(Duration::from_secs(20), discover(&account, key.as_deref()))
                .await
                .map_err(|_| CONNECTION)??;
        self.cache_models(&account, &models)
    }

    pub(super) fn cache_models(
        &self,
        account: &Account,
        models: &[String],
    ) -> Result<Account, String> {
        let json = serde_json::to_string(models).map_err(|_| INVALID)?;
        let db = self.db.lock().map_err(|_| DATABASE)?;
        let changed = db
            .execute(
                "UPDATE accounts SET discovered_models=?3 WHERE id=?1 AND revision=?2",
                params![account.id, account.revision, json],
            )
            .map_err(|_| DATABASE)?;
        if changed == 0 {
            return Err(STALE.into());
        }
        get(&db, &account.id)
    }
}
