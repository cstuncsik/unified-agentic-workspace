use super::*;
use artifacts::Format;
use serde_json::{from_value, to_value, Value};

pub(super) fn document(engine: &Engine, chat: &Chat, source: &str) -> Value {
    let empty = to_value(
        engine
            .create_document(&chat.id, "Dashboard", Format::React, None)
            .unwrap(),
    )
    .unwrap();
    save(engine, &empty, source)
}

fn save(engine: &Engine, doc: &Value, source: &str) -> Value {
    to_value(
        engine
            .save_document(
                doc["chatId"].as_str().unwrap(),
                doc["id"].as_str().unwrap(),
                doc["selected"].as_str().unwrap(),
                source,
                doc["draftVersion"].as_i64().unwrap(),
            )
            .unwrap(),
    )
    .unwrap()
}

pub(super) fn selection(doc: &Value) -> context::Selection {
    from_value(json!({"artifactId":doc["id"],"revisionId":doc["selected"]})).unwrap()
}

fn revise(account: &Account, chat: &Chat, doc: &Value) -> SendInput {
    let mut req = input(account, Some(chat), "Add a chart");
    req.artifact = Some(selection(doc));
    req
}

fn reviewed(engine: &Engine, req: &SendInput) -> Review {
    let wire = to_value(engine.prepare_chat(req).unwrap().unwrap()).unwrap();
    assert_eq!(wire, to_value(engine.inspect_chat(req).unwrap()).unwrap());
    from_value(wire).unwrap()
}

fn reload(engine: &Engine, chat: &str, doc: &Value) -> Value {
    to_value(
        engine
            .load_document(chat, doc["id"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn only_the_reviewed_version_crosses_destinations_and_forks_retain_exact_sources() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let original = add(&e, "Original");
    let other = add(&e, "Designer");
    let fake = Fake::default();
    let chat = e
        .execute(
            input(&original, None, "Create"),
            None,
            vec![],
            |_| {},
            &fake,
        )
        .await
        .unwrap();
    let first = to_value(
        e.create_document(
            &chat.id,
            "Dashboard",
            Format::React,
            Some(&chat.turns[0].run_id),
        )
        .unwrap(),
    )
    .unwrap();
    let selected = save(&e, &first, "export default () => <p>Harbor</p>\n");
    let latest = save(&e, &selected, "unshared newer version");
    e.save_document_draft(
        &chat.id,
        latest["id"].as_str().unwrap(),
        latest["selected"].as_str().unwrap(),
        Some("unfinished changes"),
        latest["draftVersion"].as_i64().unwrap(),
    )
    .unwrap();
    document(&e, &chat, "unrelated source");

    let mut req = revise(&other, &chat, &selected);
    req.model = "unknown".into();
    let review = reviewed(&e, &req);
    assert_eq!(review.history.len(), 2);
    assert_eq!(review.history[0].message.content, "Create");
    let shared = &review.history[1].message.content;
    assert!(shared.ends_with("export default () => <p>Harbor</p>\n"));
    assert_eq!(review.history[1].message.role, "user");
    assert!(!shared.contains("unfinished changes"));
    let expected = shared.clone();
    // Reusing this review for another model cannot reach the wire.
    assert!(e
        .execute(
            revise(&other, &chat, &selected),
            Some(review),
            vec![],
            |_| panic!(),
            &fake
        )
        .await
        .is_err());
    let review = reviewed(&e, &req);
    let sent = e
        .execute(req, Some(review), vec![], |_| {}, &fake)
        .await
        .unwrap();
    {
        let calls = fake.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].len(), 3);
        assert_eq!(calls[1][1].content, expected);
        let wire = to_value(&calls[1]).unwrap().to_string();
        for secret in ["partial answer", "unshared", "unfinished", "unrelated"] {
            assert!(!wire.contains(secret));
        }
    }
    let turn = &sent.turns[1];
    let sources = to_value(&turn.sources).unwrap();
    assert_eq!(sources[0]["version"], 2);
    assert_eq!(sources[0]["artifactId"], first["id"]);
    assert_eq!(sources[0]["sourceId"], selected["selected"]);
    assert!(!sources.to_string().contains("Harbor"));
    let proposed = reload(&e, &sent.id, &first);
    let proposal = &proposed["revisions"][3];
    assert_eq!(proposal["base"], selected["selected"]);
    assert_eq!(proposal["runId"], turn.run_id);
    assert_eq!(
        proposal["destination"],
        to_value(&turn.destination).unwrap()
    );
    assert_eq!(proposal["conflict"], true);
    assert_eq!(proposed["selected"], latest["selected"]);
    assert_eq!(proposed["draft"], "unfinished changes");
    let fork = e
        .branch_chat(&sent.id, Some(&format!("{}/assistant", turn.run_id)))
        .unwrap();
    let prompt = e
        .branch_chat(&fork, Some(&format!("{}/user", turn.run_id)))
        .unwrap();
    e.remove_account(&other.id, other.revision).unwrap();
    e.update_chat(&chat.id, ChatChange::Delete).unwrap();
    drop(e);
    let e = launch(&dir);
    let retained = reload(&e, &fork, &first);
    assert!(retained["draft"].is_null());
    let saved = retained["revisions"].as_array().unwrap();
    assert_eq!(saved.len(), 3);
    assert_eq!(saved[1]["id"], selected["selected"]);
    assert_eq!(saved[2], *proposal);
    assert_eq!(
        reload(&e, &prompt, &first)["revisions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    for id in [fork, prompt] {
        let chat = e.load_chat(&id).unwrap();
        let next = e
            .inspect_chat(&input(&original, Some(&chat), "Continue"))
            .unwrap();
        assert_eq!(next.history.len(), 2);
        assert_eq!(next.history[1].message.content, "Add a chart");
        assert_eq!(e.list_documents(&id).unwrap().len(), 1);
    }
}

#[tokio::test]
async fn revision_needs_ownership_review_and_room_in_the_request_even_in_a_temporary_chat() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    let chat = e
        .load_chat(&e.create_chat(None, true, false).unwrap())
        .unwrap();
    let other = e
        .load_chat(&e.create_chat(None, false, false).unwrap())
        .unwrap();
    let doc = document(&e, &chat, &"λ".repeat(64 * 1024));
    assert!(e.prepare_chat(&revise(&a, &other, &doc)).is_err());
    let mut fresh = input(&a, None, "Add a chart");
    fresh.fresh_from = Some(chat.id.clone());
    fresh.artifact = Some(selection(&doc));
    assert!(e.prepare_chat(&fresh).is_err());
    let request = || revise(&a, &chat, &doc);
    let review = || reviewed(&e, &request());
    let fake = Fake::default();
    assert!(e
        .execute(request(), None, vec![], |_| panic!(), &fake)
        .await
        .is_err());
    let error = e
        .execute(request(), Some(review()), vec![], |_| panic!(), &fake)
        .await
        .err()
        .unwrap();
    assert!(error.contains("128 KiB"));
    let exclude = vec![review().history[0].id.clone()];
    let result = e
        .execute(request(), Some(review()), exclude, |_| {}, &fake)
        .await
        .unwrap();
    assert!(result.turns[0].sources.is_empty());
    assert_eq!(reload(&e, &chat.id, &doc), doc);
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].len(), 1);
    assert_eq!(calls[0][0].content, "Add a chart");
}

#[tokio::test]
async fn stale_or_modified_reviews_fail_closed_even_between_recording_and_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    let chat = e
        .load_chat(&e.create_chat(None, false, false).unwrap())
        .unwrap();
    let doc = document(&e, &chat, "Selected");
    let fake = Fake::default();
    let request = || revise(&a, &chat, &doc);
    let mut altered = reviewed(&e, &request());
    altered.history[0].message.content.push_str("Substitution");
    assert!(e
        .execute(request(), Some(altered), vec![], |_| panic!(), &fake)
        .await
        .is_err());
    let stale = reviewed(&e, &request());
    let next = save(&e, &doc, "After review");
    assert!(e
        .execute(request(), Some(stale), vec![], |_| panic!(), &fake)
        .await
        .is_err());
    let review = reviewed(&e, &request());
    let failed = e
        .execute(
            request(),
            Some(review),
            vec![],
            |update| {
                if let Update::Started(_) = update {
                    save(&e, &next, "After recording");
                }
            },
            &fake,
        )
        .await
        .unwrap();
    assert_eq!(failed.turns[0].status, "failed");
    assert!(fake.calls.lock().unwrap().is_empty());
    assert_eq!(
        reload(&e, &chat.id, &doc)["revisions"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
}

#[tokio::test]
async fn project_removal_after_review_cannot_forward_the_previous_project() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    let project = e.save_project(None, "Trip", "Private itinerary").unwrap();
    let id = e.create_chat(Some(&project), false, false).unwrap();
    let chat = e.load_chat(&id).unwrap();
    let doc = document(&e, &chat, "Selected");
    let request = revise(&a, &chat, &doc);
    let review = reviewed(&e, &request);
    let fake = Fake::default();
    let failed = e
        .execute(
            request,
            Some(review),
            vec![],
            |update| {
                if let Update::Started(_) = update {
                    e.remove_project(&project).unwrap();
                }
            },
            &fake,
        )
        .await
        .unwrap();
    assert_eq!(failed.turns[0].status, "failed");
    assert!(fake.calls.lock().unwrap().is_empty());
    let next = reviewed(&e, &revise(&a, &failed, &doc));
    assert!(!to_value(next)
        .unwrap()
        .to_string()
        .contains("Private itinerary"));
}

#[tokio::test]
async fn local_save_while_model_runs_wins_selection_and_retry_creates_no_artifact() {
    struct WhileSending<'a>(&'a Engine, &'a Value);
    impl Transport for WhileSending<'_> {
        async fn stream(
            &self,
            request: Request<'_>,
            mut emit: impl FnMut(Delta) -> Result<(), String> + Send,
        ) -> Result<(), String> {
            assert!(request.messages[0].content.ends_with("Selected"));
            save(self.0, self.1, "Local edit");
            emit(Delta::Text("Model edit".into()))
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    let id = e.create_chat(None, false, false).unwrap();
    let chat = e.load_chat(&id).unwrap();
    let doc = document(&e, &chat, "Selected");
    let req = revise(&a, &chat, &doc);
    let review = reviewed(&e, &req);
    let sent = e
        .execute(req, Some(review), vec![], |_| {}, &WhileSending(&e, &doc))
        .await
        .unwrap();
    let saved = reload(&e, &id, &doc);
    let revisions = &saved["revisions"];
    assert_eq!(saved["selected"], revisions[2]["id"]);
    assert_eq!(revisions[2]["source"], "Local edit");
    assert_eq!(revisions[3]["source"], "Model edit");
    assert_eq!(revisions[3]["base"], doc["selected"]);
    assert_eq!(revisions[3]["conflict"], true);
    let mut retry = input(&a, Some(&sent), "Add a chart");
    retry.replace = retry.head.clone();
    let fake = Fake::default();
    let variant = e.execute(retry, None, vec![], |_| {}, &fake).await.unwrap();
    assert_eq!(fake.calls.lock().unwrap()[0].len(), 1);
    assert!(variant.turns[0].sources.is_empty());
    let fork = e
        .branch_chat(&id, Some(&format!("{}/assistant", variant.turns[0].run_id)))
        .unwrap();
    assert!(e.list_documents(&fork).unwrap().is_empty());
    assert_eq!(saved, reload(&e, &id, &doc));
}

#[tokio::test]
async fn stopping_an_artifact_request_keeps_the_draft_and_withholds_partial_source_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    let chat = e
        .load_chat(&e.create_chat(None, false, false).unwrap())
        .unwrap();
    let doc = document(&e, &chat, "Selected");
    let request = revise(&a, &chat, &doc);
    let review = reviewed(&e, &request);
    let fake = Fake {
        stall: true,
        ..Default::default()
    };
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        e.execute(
            request,
            Some(review),
            vec![],
            |update| {
                if let Update::Partial { run_id, .. } = update {
                    e.save_document_draft(
                        &chat.id,
                        doc["id"].as_str().unwrap(),
                        doc["selected"].as_str().unwrap(),
                        Some("Typing"),
                        doc["draftVersion"].as_i64().unwrap(),
                    )
                    .unwrap();
                    e.stop_chat(&run_id).unwrap();
                }
            },
            &fake,
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(result.turns[0].status, "stopped");
    drop(e);
    let e = launch(&dir);
    let current = reload(&e, &chat.id, &doc);
    assert_eq!(current["draft"], "Typing");
    assert_eq!(current["revisions"], doc["revisions"]);
    let chat = e.load_chat(&chat.id).unwrap();
    let next = e.inspect_chat(&input(&a, Some(&chat), "Next")).unwrap();
    assert_eq!(next.history.len(), 1);
    assert_eq!(next.history[0].message.content, "Add a chart");
}
