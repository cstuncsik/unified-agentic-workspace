use super::*;
use crate::engine::Profile;
use serde_json::json;
use tempfile::TempDir;

fn launch(dir: &TempDir) -> Engine {
    Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap()
}

fn add(engine: &Engine, name: &str) -> Account {
    engine
        .save_account(
            serde_json::from_value(json!({
                "name": name, "endpoint":"http://127.0.0.1:12345/v1",
                "provider":"openAi", "apiKey":"fixture-key", "manualModels":["gpt-4o","unknown"],
            }))
            .unwrap(),
        )
        .unwrap()
}

fn input(account: &Account, chat: Option<&Chat>, prompt: &str) -> SendInput {
    SendInput {
        artifact: None,
        tools: None,
        chat_id: chat.map(|c| c.id.clone()),
        head: chat
            .and_then(|c| c.turns.last())
            .map(|turn| turn.run_id.clone()),
        review_draft: false,
        fresh_from: None,
        fresh_replace: None,
        fresh: false,
        preserve_draft: false,
        replace: None,
        prompt: prompt.into(),
        account_id: account.id.clone(),
        revision: account.revision,
        model: "gpt-4o".into(),
        reasoning: None,
    }
}

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<Vec<Message>>>,
    stall: bool,
    fail: bool,
}

impl Transport for Fake {
    async fn stream(
        &self,
        req: Request<'_>,
        mut emit: impl FnMut(Delta) -> Result<(), String> + Send,
    ) -> Result<(), String> {
        self.calls.lock().unwrap().push(req.messages.to_vec());
        emit(Delta::Text("partial".to_owned()))?;
        if self.stall {
            std::future::pending::<()>().await;
        }
        if self.fail {
            return Err("Lost connection".into());
        }
        emit(Delta::Text(" answer".to_owned()))?;
        emit(Delta::Usage(providers::Usage {
            input: Some(8),
            output: Some(6),
        }))?;
        Ok(())
    }
}

#[tokio::test]
async fn pending_is_durable_before_send_and_stopping_a_stalled_provider_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Work");
    let fake = Fake {
        stall: true,
        ..Fake::default()
    };
    let update = |event| match event {
        Update::Started(c) => {
            let saved = engine.load_chat(&c.id).unwrap();
            assert_eq!(saved.turns[0].status, "pending");
            assert_eq!(saved.turns[0].prompt, "question");
            assert!(fake.calls.lock().unwrap().is_empty());
            assert!(engine
                .prepare_chat(&input(&account, Some(&saved), "duplicate"))
                .is_err());
        }
        Update::Partial { run_id, text } => {
            assert_eq!(text, "partial");
            engine.stop_chat(&run_id).unwrap();
        }
    };
    let c = tokio::time::timeout(
        Duration::from_secs(2),
        engine.execute(
            input(&account, None, "question"),
            None,
            vec![],
            update,
            &fake,
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(c.turns[0].status, "stopped");
    assert!(c.usage.estimated);
    assert!(Engine::open(Profile::isolated(dir.path()).unwrap()).is_err());
    drop(engine);
    let engine = launch(&dir);
    let saved = engine.load_chat(&c.id).unwrap();
    assert_eq!(saved.turns[0].text, "partial");
    assert_eq!(saved.turns[0].status, "stopped");
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    assert_eq!(engine.list_chats().unwrap().len(), 1);
    assert!(!serde_json::to_string(&saved)
        .unwrap()
        .contains("fixture-key"));
}

#[tokio::test]
async fn crash_recovers_checkpoint_once_without_replay() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake {
        stall: true,
        ..Fake::default()
    };
    let engine = launch(&dir);
    let account = add(&engine, "Personal");
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut ready = Some(tx);
    let active = engine.execute(
        input(&account, None, "question"),
        None,
        vec![],
        |event| {
            if let Update::Partial { .. } = event {
                ready.take().unwrap().send(()).unwrap();
            }
        },
        &fake,
    );
    tokio::select! {
        _ = rx => (),
        _ = active => panic!("stream ended early"),
        _ = tokio::time::sleep(Duration::from_secs(2)) => panic!("missing checkpoint"),
    }
    drop(engine);
    for _ in 0..2 {
        let engine = launch(&dir);
        let saved = engine
            .load_chat(&engine.list_chats().unwrap()[0].id)
            .unwrap();
        assert_eq!(saved.turns[0].status, "interrupted");
        assert_eq!(saved.turns[0].text, "partial");
        assert_eq!(fake.calls.lock().unwrap().len(), 1);
        let events: String = engine
            .connection()
            .unwrap()
            .query_row(
                "SELECT group_concat(status,',' ORDER BY seq) FROM run_events",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(events, "pending,streaming,interrupted");
    }
}

#[tokio::test]
async fn retries_edits_and_their_continuations_are_immutable_after_account_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Work");
    let mut fake = Fake {
        fail: true,
        ..Fake::default()
    };
    let failed = engine
        .execute(
            input(&account, None, "question"),
            None,
            vec![],
            |_| {},
            &fake,
        )
        .await
        .unwrap();
    assert_eq!(failed.turns[0].status, "failed");
    assert_eq!(failed.turns[0].text, "partial");
    fake.fail = false;
    let mut retry = input(&account, Some(&failed), "question");
    retry.replace = retry.head.clone();
    let fixed = engine
        .execute(retry, None, vec![], |_| {}, &fake)
        .await
        .unwrap();
    assert_eq!(fixed.turns.len(), 1);
    assert_eq!(fixed.turns[0].status, "completed");
    assert_eq!(fixed.turns[0].variants.len(), 2);
    assert_eq!(
        fixed.turns[0].usage.price_date.as_deref(),
        Some("2026-12-22")
    );
    assert_eq!(fixed.turns[0].usage.cost, Some(0.00008));
    assert!(!fixed.turns[0].usage.estimated);
    assert_eq!(fake.calls.lock().unwrap()[1].len(), 1);
    let next = engine
        .execute(
            input(&account, Some(&fixed), "follow up"),
            None,
            vec![],
            |_| {},
            &fake,
        )
        .await
        .unwrap();
    assert_eq!(fake.calls.lock().unwrap()[2].len(), 3);
    let mut edit = input(&account, Some(&next), "edit");
    edit.replace = Some(fixed.turns[0].run_id.clone());
    edit.model = "unknown".into();
    let edited = engine
        .execute(edit, None, vec![], |_| {}, &fake)
        .await
        .unwrap();
    assert_eq!(edited.turns[0].variants.len(), 3);
    assert_eq!(edited.turns[0].prompt, "edit");
    assert_eq!(edited.usage.cost, None);
    assert_eq!(edited.usage.input, Some(26));
    engine
        .remove_account(&account.id, account.revision)
        .unwrap();
    let old = engine
        .select_variant(&fixed.id, &fixed.turns[0].run_id)
        .unwrap();
    assert_eq!(old.turns.len(), 2);
    assert_eq!(old.turns[1].prompt, "follow up");
    assert_eq!(old.turns[0].destination.account_name, "Work");
    assert_eq!(old.turns[0].destination.model, "gpt-4o");
    assert_eq!(fake.calls.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn approval_is_bound_to_account_content_and_head_and_exclusions_carry_forward() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let a = add(&engine, "First");
    let b = add(&engine, "Second");
    let fake = Fake::default();
    let c = engine
        .execute(input(&a, None, "keep private"), None, vec![], |_| {}, &fake)
        .await
        .unwrap();
    let next = || input(&b, Some(&c), "follow up");
    let review = || engine.prepare_chat(&next()).unwrap().unwrap();
    assert_eq!(review().history.len(), 2);
    assert_eq!(review().history[0].message.content, "keep private");
    assert_eq!(review().destination.account_name, "Second");
    let mut altered = review();
    altered.history[0].message.content = "changed".into();
    for invalid in [None, Some(altered)] {
        assert!(engine
            .execute(next(), invalid, vec![], |_| panic!(), &fake)
            .await
            .is_err());
    }
    let mut edited = next();
    edited.prompt = "edited".into();
    assert!(engine
        .execute(edited, Some(review()), vec![], |_| panic!(), &fake)
        .await
        .is_err());
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    let original = review();
    let exclude = original.history.iter().map(|p| p.id.clone()).collect();
    let stale = review();
    let second = engine
        .execute(next(), Some(original), exclude, |_| {}, &fake)
        .await
        .unwrap();
    assert!(engine
        .execute(next(), Some(stale), vec![], |_| panic!(), &fake)
        .await
        .is_err());
    assert_eq!(second.turns[0].prompt, "keep private");
    let mut other_model = input(&b, Some(&second), "continue");
    other_model.model = "unknown".into();
    assert!(engine.prepare_chat(&other_model).unwrap().is_none());
    engine
        .execute(other_model, None, vec![], |_| {}, &fake)
        .await
        .unwrap();
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[1].len(), 1);
    assert_eq!(calls[2].len(), 3);
    assert!(!calls[2].iter().any(|p| p.content.contains("private")));
}

#[tokio::test]
async fn changed_endpoint_even_on_retry_needs_review_and_stale_settings_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Work");
    let fake = Fake::default();
    let first = engine
        .execute(
            input(&account, None, "question"),
            None,
            vec![],
            |_| {},
            &fake,
        )
        .await
        .unwrap();
    let endpoint = "http://127.0.0.1:11434/v1";
    let changed = engine.save_account(serde_json::from_value(json!({
        "id":account.id, "revision":account.revision, "name":"Work",
        "provider":"openAi","endpoint":endpoint,"reuseKeyAt":endpoint,"manualModels":["gpt-4o"]
    })).unwrap()).unwrap();
    assert!(engine
        .prepare_chat(&input(&account, Some(&first), "prompt"))
        .is_err());
    let mut next = input(&changed, Some(&first), "question");
    next.replace = next.head.clone();
    let review = engine.prepare_chat(&next).unwrap().unwrap();
    assert_eq!(review.destination.endpoint, endpoint);
    assert_eq!(review.history.len(), 0);
    assert!(engine
        .execute(next, None, vec![], |_| panic!(), &fake)
        .await
        .is_err());
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
}

#[test]
fn missing_models_unsupported_reasoning_and_oversized_input_are_rejected_before_send() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Work");
    let mut next = input(&account, None, "prompt");
    next.model = "missing".into();
    assert!(engine.prepare_chat(&next).is_err());
    next.model = "unknown".into();
    next.reasoning = Some("high".into());
    assert!(engine.prepare_chat(&next).is_err());
    next.reasoning = None;
    next.prompt = "a".repeat(128 * 1024 + 1);
    assert!(engine.prepare_chat(&next).is_err());
    assert!(engine.list_chats().unwrap().is_empty());
}

#[tokio::test]
async fn failed_seal_does_not_claim_an_orphan_is_still_streaming() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Work");
    engine
        .connection()
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER disk_full BEFORE INSERT ON message_parts WHEN NEW.role='assistant'
         BEGIN SELECT RAISE(ABORT,'no space'); END;",
        )
        .unwrap();
    let fake = Fake::default();
    assert!(engine
        .execute(input(&account, None, "Hello"), None, vec![], |_| {}, &fake)
        .await
        .is_err());
    let id = engine.list_chats().unwrap()[0].id.clone();
    assert!(engine.load_chat(&id).is_err());
    engine
        .connection()
        .unwrap()
        .execute_batch("DROP TRIGGER disk_full")
        .unwrap();
    assert_eq!(
        engine.load_chat(&id).unwrap().turns[0].status,
        "interrupted"
    );
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
}

mod artifact_context;
mod history;

mod library;

mod coding;
mod delegation;
mod permissions;
