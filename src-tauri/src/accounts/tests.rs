use super::*;
use crate::{engine::Profile, providers::fixture};
use serde_json::json;
use tempfile::TempDir;

const KEY: &str = "fixture-key-private";

fn setup() -> (TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap();
    (dir, engine)
}

fn input() -> AccountInput {
    serde_json::from_value(json!({
        "name":"Work", "provider":"anthropic", "endpoint":"https://example.com/v1/", "apiKey":KEY,
    }))
    .unwrap()
}

fn edit(account: &Account) -> AccountInput {
    AccountInput {
        id: Some(account.id.clone()),
        revision: Some(account.revision),
        provider: account.provider,
        endpoint: account.endpoint.clone(),
        api_key: None,
        name: account.name.clone(),
        manual_models: account.manual_models.clone(),
        ..input()
    }
}

#[test]
fn metadata_never_exposes_keys_and_deletion_removes_the_credential() {
    let (dir, engine) = setup();
    let account = engine.save_account(input()).unwrap();
    assert_eq!(account.endpoint, "https://example.com/v1");
    assert_eq!(engine.credential(&account).unwrap().as_deref(), Some(KEY));
    let payload = serde_json::to_string(&engine.list_accounts().unwrap()).unwrap();
    assert!(!payload.contains(KEY) && !payload.contains("keyRef") && !payload.contains("key_ref"));
    for name in ["chat.sqlite", "chat.sqlite-wal"] {
        let bytes = std::fs::read(dir.path().join("v1").join(name)).unwrap();
        assert!(!bytes
            .windows(KEY.len())
            .any(|window| window == KEY.as_bytes()));
    }
    engine
        .remove_account(&account.id, account.revision)
        .unwrap();
    assert!(engine.list_accounts().unwrap().is_empty());
    assert_eq!(
        dir.path().join("v1/keystore").read_dir().unwrap().count(),
        0
    );
}

#[test]
fn endpoint_change_requires_revision_bound_confirmation_and_drops_stale_models() {
    let (_dir, engine) = setup();
    let one = engine.save_account(input()).unwrap();
    let two = engine
        .save_account(AccountInput {
            name: "Personal".into(),
            ..input()
        })
        .unwrap();
    engine.cache_models(&one, &["work".into()]).unwrap();
    engine.cache_models(&two, &["personal".into()]).unwrap();
    let new_url = "https://other.example/v1";
    let change = || AccountInput {
        endpoint: new_url.into(),
        ..edit(&one)
    };
    assert!(engine
        .save_account(change())
        .unwrap_err()
        .contains("Confirm"));
    assert!(engine
        .save_account(AccountInput {
            reuse_key_at: Some(one.endpoint.clone()),
            ..change()
        })
        .is_err());
    let retyped = AccountInput {
        api_key: Some(format!(" {KEY} ")),
        ..change()
    };
    assert_eq!(engine.save_account(retyped).unwrap_err(), REUSE);
    assert_eq!(engine.credential(&one).unwrap().as_deref(), Some(KEY));
    let changed = engine
        .save_account(AccountInput {
            reuse_key_at: Some(new_url.into()),
            ..change()
        })
        .unwrap();
    assert!(changed.models.is_empty());
    assert_eq!(engine.credential(&changed).unwrap().as_deref(), Some(KEY));
    assert_eq!(engine.credential(&one).unwrap_err(), STALE);
    assert_eq!(
        engine.cache_models(&one, &["late".into()]).unwrap_err(),
        STALE
    );
    assert_eq!(engine.save_account(edit(&one)).unwrap_err(), STALE);
    assert_eq!(
        engine.remove_account(&one.id, one.revision).unwrap_err(),
        STALE
    );
    let all = engine.list_accounts().unwrap();
    assert!(all[0].models.is_empty());
    assert_eq!(all[1].models, ["personal"]);
}

#[test]
fn rotating_or_removing_a_key_preserves_manual_models_only() {
    let (_dir, engine) = setup();
    let account = engine
        .save_account(AccountInput {
            provider: Provider::Compatible,
            manual_models: vec!["manual".into()],
            ..input()
        })
        .unwrap();
    let cached = engine
        .cache_models(&account, &["server".into(), "manual".into()])
        .unwrap();
    assert_eq!(cached.models, ["manual", "server"]);
    let rotated = engine
        .save_account(AccountInput {
            api_key: Some("new-key".into()),
            ..edit(&account)
        })
        .unwrap();
    assert_eq!(rotated.models, ["manual"]);
    assert_eq!(
        engine.credential(&rotated).unwrap().as_deref(),
        Some("new-key")
    );
    let cleared = engine
        .save_account(AccountInput {
            clear_key: true,
            ..edit(&rotated)
        })
        .unwrap();
    assert!(!cleared.has_key);
    assert_eq!(engine.credential(&cleared).unwrap(), None);
}

#[test]
fn failed_writes_rollback_keychain_and_metadata() {
    let (dir, engine) = setup();
    let account = engine.save_account(input()).unwrap();
    engine.db.lock().unwrap().execute_batch(
        "CREATE TRIGGER fail BEFORE UPDATE ON accounts BEGIN SELECT RAISE(ABORT,'failed'); END;"
    ).unwrap();
    let error = engine
        .save_account(AccountInput {
            api_key: Some("new-key".into()),
            ..edit(&account)
        })
        .unwrap_err();
    assert_eq!(error, DATABASE);
    assert_eq!(engine.credential(&account).unwrap().as_deref(), Some(KEY));
    assert_eq!(
        dir.path().join("v1/keystore").read_dir().unwrap().count(),
        1
    );
}

#[test]
fn missing_or_locked_credentials_fail_closed() {
    struct Locked;
    impl KeyStore for Locked {
        fn get(&self, _: &str) -> Result<Option<String>, KeyStoreError> {
            Err(KeyStoreError::NoBackend)
        }
        fn set(&self, _: &str, _: &str) -> Result<(), KeyStoreError> {
            Err(KeyStoreError::NoBackend)
        }
        fn delete(&self, _: &str) -> Result<(), KeyStoreError> {
            panic!("locked")
        }
    }
    assert!(read_key(&Locked, "test").unwrap_err().contains("Unlock"));
    assert!(
        replace_key::<()>(&Locked, None, Some(KEY), false, |_| panic!())
            .unwrap_err()
            .contains("Unlock")
    );
    let (_dir, engine) = setup();
    let account = engine.save_account(input()).unwrap();
    let reference = stored(&engine.db.lock().unwrap(), &account.id)
        .unwrap()
        .key_ref
        .unwrap();
    engine.profile().keystore().delete(&reference).unwrap();
    assert_eq!(engine.credential(&account).unwrap_err(), MISSING_KEY);
}

#[test]
fn rejects_invalid_endpoints_and_missing_or_misplaced_credentials() {
    let (dir, engine) = setup();
    for url in [
        "https://user:password@example.com/v1",
        "https://example.com/v1?token=hidden",
        "https://example.com/v1#hidden",
        "http://example.com",
        "file:///tmp",
        "invalid",
    ] {
        assert!(engine
            .save_account(AccountInput {
                endpoint: url.into(),
                ..input()
            })
            .is_err());
    }
    for provider in [Provider::OpenAi, Provider::Anthropic] {
        assert!(engine
            .save_account(AccountInput {
                provider,
                api_key: None,
                ..input()
            })
            .is_err());
    }
    assert!(engine
        .save_account(AccountInput {
            name: KEY.into(),
            ..input()
        })
        .is_err());
    assert!(!dir.path().join("v1/keystore").exists());
}

#[tokio::test]
async fn discovery_tests_a_connection_without_generating_and_persists_the_catalog() {
    let (dir, engine) = setup();
    let (endpoint, request) = fixture(200, r#"{"data":[{"id":"beta"},{"id":"alpha"}]}"#);
    let account = engine
        .save_account(AccountInput {
            provider: Provider::Ollama,
            api_key: None,
            endpoint,
            ..input()
        })
        .unwrap();
    let refreshed = engine
        .refresh_models(&account.id, account.revision)
        .await
        .unwrap();
    assert_eq!(refreshed.models, ["alpha", "beta"]);
    let request = request.join().unwrap();
    assert!(request.starts_with("GET /v1/models "));
    assert!(!request.to_lowercase().contains("authorization:"));
    drop(engine);
    let reopened = Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap();
    assert_eq!(
        reopened.list_accounts().unwrap()[0].models,
        refreshed.models
    );
}

#[tokio::test]
async fn discovery_rejects_echoed_secrets_and_keeps_cached_models_on_failure() {
    let (_dir, engine) = setup();
    let echo = json!({"data":[{"id":KEY}]}).to_string();
    for (code, body) in [(401, KEY), (200, &echo[..])] {
        let (endpoint, request) = fixture(code, body);
        let account = engine
            .save_account(AccountInput {
                endpoint,
                ..input()
            })
            .unwrap();
        engine.cache_models(&account, &["cached".into()]).unwrap();
        let error = engine
            .refresh_models(&account.id, account.revision)
            .await
            .unwrap_err();
        assert!(!error.contains(KEY));
        assert!(request
            .join()
            .unwrap()
            .contains(&format!("x-api-key: {KEY}")));
        assert_eq!(
            engine.list_accounts().unwrap().last().unwrap().models,
            ["cached"]
        );
    }
}

#[test]
fn identical_destinations_need_distinct_names() {
    let (dir, engine) = setup();
    let saved = engine.save_account(input()).unwrap();
    assert!(engine
        .save_account(AccountInput {
            name: "  work ".into(),
            ..input()
        })
        .unwrap_err()
        .contains("distinct"));
    assert_eq!(
        dir.path().join("v1/keystore").read_dir().unwrap().count(),
        1
    );
    assert_eq!(engine.save_account(edit(&saved)).unwrap().id, saved.id);
}
