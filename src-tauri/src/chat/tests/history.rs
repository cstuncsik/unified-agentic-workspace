use super::*;

fn summary(engine: &Engine, id: &str) -> Summary {
    engine
        .list_chats()
        .unwrap()
        .into_iter()
        .find(|s| s.id == id)
        .unwrap()
}

fn saved(text: &str, selection: &str, review: bool) -> Draft {
    Draft {
        text: text.into(),
        selection: selection.into(),
        review,
    }
}

fn child(engine: &Engine, parent: &str) -> Chat {
    let id = engine.branch_chat(parent, None).unwrap();
    engine.load_chat(&id).unwrap()
}

fn fork(engine: &Engine, source: &Chat, index: usize, role: &str) -> Chat {
    let point = format!("{}/{role}", source.turns[index].run_id);
    let id = engine.branch_chat(&source.id, Some(&point)).unwrap();
    let branch = summary(engine, &id);
    assert_eq!(branch.relation, "fork");
    assert_eq!(branch.parent_id.as_ref(), Some(&source.id));
    assert_eq!(branch.fork_point.as_ref(), Some(&point));
    engine.load_chat(&id).unwrap()
}

async fn send(engine: &Engine, fake: &Fake, input: SendInput) -> Chat {
    engine
        .execute(input, None, vec![], |_| {}, fake)
        .await
        .unwrap()
}

fn contents(fake: &Fake, index: usize) -> Vec<String> {
    fake.calls.lock().unwrap()[index]
        .iter()
        .map(|m| m.content.clone())
        .collect()
}

#[tokio::test]
async fn nested_chats_restore_selection_drafts_titles_and_expansion_without_sharing_history() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Studio");
    let fake = Fake::default();
    engine
        .save_draft(None, &saved("  Launch\n plan", "first", false))
        .unwrap();
    let root = send(&engine, &fake, input(&account, None, "  Launch\n plan")).await;
    assert_eq!(summary(&engine, &root.id).preview, "Launch plan");
    let scratch = engine.new_draft().unwrap();
    assert!(scratch.text.is_empty() && scratch.selection.is_empty() && !scratch.review);
    let first = child(&engine, &root.id);
    assert_eq!(summary(&engine, &first.id).relation, "child");
    assert!(first.turns.is_empty());
    engine
        .update_chat(
            &first.id,
            ChatChange::Rename {
                title: "  Independent     estimate ".into(),
            },
        )
        .unwrap();
    for invalid in ["   ".into(), "x".repeat(121)] {
        assert!(engine
            .update_chat(&first.id, ChatChange::Rename { title: invalid })
            .is_err());
    }
    let first = send(&engine, &fake, input(&account, Some(&first), "estimate")).await;
    assert_eq!(contents(&fake, 1), ["estimate"]);
    assert_eq!(summary(&engine, &first.id).preview, "Independent estimate");
    let mut last = first.id.clone();
    for _ in 0..16 {
        engine
            .update_chat(&last, ChatChange::Expand { value: true })
            .unwrap();
        last = child(&engine, &last).id;
    }
    {
        let db = engine.connection().unwrap();
        for parent in [&root.id, &last] {
            assert!(db
                .execute(
                    "UPDATE conversations SET parent_id=?1 WHERE id=?2",
                    [parent, &root.id]
                )
                .is_err());
        }
        assert!(db
            .execute(
                "INSERT INTO conversations(id,parent_id,updated_at) VALUES('self','self','now')",
                []
            )
            .is_err());
        assert!(!db
            .prepare("SELECT 1 FROM runs WHERE parent_run_id IS NOT NULL OR actor<>'user'")
            .unwrap()
            .exists([])
            .unwrap());
    }
    assert!(engine.branch_chat("missing", None).is_err());
    engine
        .save_draft(Some(&first.id), &saved("keep first", "model-1", false))
        .unwrap();
    engine
        .save_draft(Some(&last), &saved("keep last", "model-2", false))
        .unwrap();
    engine
        .save_draft(None, &saved("scratch", "model-3", true))
        .unwrap();
    engine
        .update_chat(&last, ChatChange::Star { value: true })
        .unwrap();
    engine
        .update_chat(&root.id, ChatChange::Archive { value: true })
        .unwrap();
    engine.select_chat(Some(&last)).unwrap();
    drop(engine);

    let engine = launch(&dir);
    assert!(summary(&engine, &root.id).archived);
    assert!(!summary(&engine, &root.id).expanded);
    assert!(summary(&engine, &first.id).expanded);
    assert!(summary(&engine, &last).starred);
    assert!(summary(&engine, &last).selected);
    let scratch = engine.new_draft().unwrap();
    assert_eq!(scratch.text, "scratch");
    assert_eq!(scratch.selection, "model-3");
    assert!(!scratch.review);
    let draft = engine.load_chat(&first.id).unwrap().draft;
    assert_eq!(draft.text, "keep first");
    assert_eq!(draft.selection, "model-1");
    let deepest = engine.load_chat(&last).unwrap();
    assert_eq!(deepest.draft.text, "keep last");
    assert_eq!(deepest.draft.selection, "model-2");
    let deepest = send(
        &engine,
        &fake,
        input(&account, Some(&deepest), "First prompt"),
    )
    .await;
    assert_eq!(deepest.draft.text, "keep last");
    assert_eq!(deepest.draft.selection, "model-2");
    assert_eq!(summary(&engine, &last).preview, "First prompt");
    engine.update_chat(&root.id, ChatChange::Delete).unwrap();
    assert_eq!(summary(&engine, &first.id).parent_id, None);
    assert!(!summary(&engine, &first.id).archived);
    assert_eq!(
        engine.load_chat(&first.id).unwrap().turns[0].prompt,
        "estimate"
    );
    assert!(engine.load_chat(&root.id).is_err());
    engine.select_chat(None).unwrap();
    assert!(!engine.list_chats().unwrap().iter().any(|c| c.selected));
}

#[tokio::test]
async fn forks_freeze_visible_variants_through_either_role_across_source_edits_and_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Field notes");
    let fake = Fake::default();
    let first = send(&engine, &fake, input(&account, None, "Launch")).await;
    let second = send(&engine, &fake, input(&account, Some(&first), "Original")).await;
    let mut edit = input(&account, Some(&second), "Selected");
    edit.replace = edit.head.clone();
    let edited = send(&engine, &fake, edit).await;
    let source = send(
        &engine,
        &fake,
        input(&account, Some(&edited), "Past the fork"),
    )
    .await;
    assert!(engine
        .branch_chat(
            &source.id,
            Some(&format!("{}/user", second.turns[1].run_id))
        )
        .is_err());
    assert!(engine
        .branch_chat(&source.id, Some("non-existent/assistant"))
        .is_err());
    assert_eq!(engine.list_chats().unwrap().len(), 1);

    let snapshot = fork(&engine, &source, 1, "assistant");
    let prompt_only = fork(&engine, &snapshot, 1, "user");
    assert_eq!(snapshot.turns.len(), 2);
    assert!(snapshot
        .turns
        .iter()
        .all(|t| t.inherited && t.variants.len() == 1));
    assert_eq!(snapshot.turns[1].prompt, "Selected");
    assert_eq!(snapshot.turns[1].usage.input, Some(8));
    assert!(snapshot.usage.input.is_none());
    assert!(prompt_only.turns[1].prompt_only);
    assert!(prompt_only.turns[1].text.is_empty());
    assert!(engine
        .select_variant(&snapshot.id, &source.turns[1].run_id)
        .is_err());
    let mut illegal = input(&account, Some(&snapshot), "Edit inherited");
    illegal.replace = illegal.head.clone();
    assert!(engine.prepare_chat(&illegal).is_err());
    assert!(engine
        .connection()
        .unwrap()
        .execute("UPDATE fork_turns SET prompt='changed'", [])
        .is_err());

    let old = engine
        .select_variant(&source.id, &second.turns[1].run_id)
        .unwrap();
    let mut retry = input(&account, Some(&old), "Original");
    retry.replace = retry.head.clone();
    let retried = send(&engine, &fake, retry).await;
    let mut edit = input(&account, Some(&retried), "Edited after fork");
    edit.replace = Some(first.turns[0].run_id.clone());
    send(&engine, &fake, edit).await;
    engine.update_chat(&source.id, ChatChange::Delete).unwrap();
    drop(engine);

    let engine = launch(&dir);
    assert_eq!(summary(&engine, &snapshot.id).parent_id, None);
    assert_eq!(
        serde_json::to_value(engine.load_chat(&snapshot.id).unwrap()).unwrap(),
        serde_json::to_value(&snapshot).unwrap()
    );
    let mut next = input(&account, Some(&snapshot), "Another model");
    next.model = "unknown".into();
    let local = send(&engine, &fake, next).await;
    assert_eq!(
        contents(&fake, 6),
        [
            "Launch",
            "partial answer",
            "Selected",
            "partial answer",
            "Another model"
        ]
    );
    assert_eq!(local.usage.input, Some(8));
    assert_eq!(local.turns[2].destination.model, "unknown");
    assert!(!local.turns[2].inherited);
    let mut edit = input(&account, Some(&local), "Change local");
    edit.replace = edit.head.clone();
    let changed = send(&engine, &fake, edit).await;
    assert_eq!(changed.turns[2].variants.len(), 2);
    assert_eq!(
        contents(&fake, 7),
        [
            "Launch",
            "partial answer",
            "Selected",
            "partial answer",
            "Change local"
        ]
    );
    engine
        .update_chat(&snapshot.id, ChatChange::Delete)
        .unwrap();
    send(
        &engine,
        &fake,
        input(&account, Some(&prompt_only), "No reply"),
    )
    .await;
    assert_eq!(
        contents(&fake, 8),
        ["Launch", "partial answer", "Selected", "No reply"]
    );
    assert!(engine.search_chats("Past the fork").unwrap().is_empty());
    assert_eq!(
        engine.search_chats("selected").unwrap()[0].id,
        prompt_only.id
    );
}

#[tokio::test]
async fn inherited_exclusions_survive_even_an_earlier_fork_and_cancelled_transfer() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let origin = add(&engine, "Original");
    let target = add(&engine, "Another account");
    let fake = Fake::default();
    let first = send(&engine, &fake, input(&origin, None, "Private")).await;
    let next = input(&target, Some(&first), "Follow up");
    let review = engine.prepare_chat(&next).unwrap().unwrap();
    let exclude = vec![review.history[0].id.clone()];
    let shared = engine
        .execute(next, Some(review), exclude, |_| {}, &fake)
        .await
        .unwrap();
    let snapshot = fork(&engine, &shared, 0, "assistant");
    assert!(snapshot.turns[0].prompt_excluded);
    let next = || input(&target, Some(&snapshot), "Confirm");
    let review = engine.prepare_chat(&next()).unwrap().unwrap();
    assert_eq!(review.destination.account_id, target.id);
    assert_eq!(review.history.len(), 1);
    assert_eq!(review.history[0].message.content, "partial answer");
    assert!(engine
        .execute(next(), None, vec![], |_| panic!(), &fake)
        .await
        .is_err());
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
    let exclude = vec![review.history[0].id.clone()];
    let sent = engine
        .execute(next(), Some(review), exclude, |_| {}, &fake)
        .await
        .unwrap();
    assert_eq!(contents(&fake, 2), ["Confirm"]);
    let nested = fork(&engine, &sent, 0, "assistant");
    assert!(nested.turns[0].prompt_excluded && nested.turns[0].reply_excluded);
    send(&engine, &fake, input(&origin, Some(&nested), "Continue")).await;
    assert_eq!(contents(&fake, 3), ["Continue"]);
}

#[tokio::test]
async fn search_finds_literal_unicode_titles_old_variants_and_replies_but_no_drafts_or_credentials()
{
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Studio");
    let fake = Fake::default();
    let original = send(&engine, &fake, input(&account, None, "Été 50%_")).await;
    engine
        .update_chat(
            &original.id,
            ChatChange::Rename {
                title: "BUDAPEST".into(),
            },
        )
        .unwrap();
    let mut edit = input(&account, Some(&original), "Different");
    edit.replace = edit.head.clone();
    send(&engine, &fake, edit).await;
    engine
        .update_chat(&original.id, ChatChange::Archive { value: true })
        .unwrap();
    engine
        .save_draft(Some(&original.id), &saved("Unsent", "Private model", false))
        .unwrap();
    let title = engine.search_chats("budapest").unwrap();
    assert_eq!(title[0].run_id, None);
    let found = engine.search_chats("ÉTÉ 50%_").unwrap();
    assert_eq!(found[0].run_id.as_ref(), Some(&original.turns[0].run_id));
    assert_eq!(found[0].snippet, "Été 50%_");
    assert_eq!(engine.search_chats("Partial ANS").unwrap().len(), 1);
    for query in [
        "   ",
        "%D",
        "Unsent",
        "Private model",
        "Studio",
        "fixture-key",
    ] {
        assert!(engine.search_chats(query).unwrap().is_empty());
    }
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn returned_drafts_require_review_after_restart_and_fresh_send_consumes_only_the_returned_draft(
) {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Studio");
    let fake = Fake::default();
    let parent = send(&engine, &fake, input(&account, None, "Plan")).await;
    let draft = "Chosen child result";
    engine
        .save_draft(Some(&parent.id), &saved(draft, "chosen", true))
        .unwrap();
    engine
        .save_draft(None, &saved(draft, "other", false))
        .unwrap();
    drop(engine);
    let engine = launch(&dir);
    let parent = engine.load_chat(&parent.id).unwrap();
    assert!(parent.draft.review);
    assert_eq!(parent.draft.selection, "chosen");
    let next = input(&account, Some(&parent), draft);
    let review = engine.prepare_chat(&next).unwrap().unwrap();
    assert_eq!(review.prompt, draft);
    assert!(engine
        .execute(next, None, vec![], |_| panic!(), &fake)
        .await
        .is_err());
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    // A retry opened fresh need not consume an unrelated, identical draft.
    let mut retry = input(&account, None, draft);
    retry.fresh_from = Some(parent.id.clone());
    retry.preserve_draft = true;
    send(&engine, &fake, retry).await;
    let retained = engine.load_chat(&parent.id).unwrap().draft;
    assert_eq!(retained.text, draft);
    assert_eq!(retained.selection, "chosen");
    let mut fresh = input(&account, None, draft);
    fresh.fresh_from = Some(parent.id.clone());
    send(&engine, &fake, fresh).await;
    assert_eq!(contents(&fake, 2), [draft]);
    let parent = engine.load_chat(&parent.id).unwrap();
    assert!(
        parent.draft.text.is_empty() && parent.draft.selection.is_empty() && !parent.draft.review
    );
    let scratch = engine.new_draft().unwrap();
    assert_eq!(scratch.text, draft);
    assert_eq!(scratch.selection, "other");

    for id in [None, Some(parent.id.as_str())] {
        engine.save_draft(id, &saved("", "stale", true)).unwrap();
    }
    let empty = engine.load_chat(&parent.id).unwrap().draft;
    assert!(empty.selection.is_empty() && !empty.review);
    assert!(engine.new_draft().unwrap().selection.is_empty());
}

#[tokio::test]
async fn stopping_an_archived_parent_leaves_its_active_child_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Studio");
    let first = send(&engine, &Fake::default(), input(&account, None, "Plan")).await;
    assert!(summary(&engine, &first.id).selected);
    let other = child(&engine, &first.id);
    let stalled = Fake {
        stall: true,
        ..Fake::default()
    };
    let (tx, mut ready) = tokio::sync::mpsc::unbounded_channel();
    let start = |chat: &Chat| {
        engine.execute(
            input(&account, Some(chat), "Continue"),
            None,
            vec![],
            |event| {
                if let Update::Partial { run_id, .. } = event {
                    tx.send(run_id).unwrap();
                }
            },
            &stalled,
        )
    };
    let parent_request = start(&first);
    let child_request = start(&other);
    tokio::pin!(parent_request, child_request);
    let control = async {
        ready.recv().await.unwrap();
        ready.recv().await.unwrap();
        engine.select_chat(Some(&other.id)).unwrap();
        engine
            .update_chat(&first.id, ChatChange::Expand { value: false })
            .unwrap();
        engine
            .update_chat(&first.id, ChatChange::Archive { value: true })
            .unwrap();
        assert!(engine.update_chat(&first.id, ChatChange::Delete).is_err());
        let parent = engine.load_chat(&first.id).unwrap();
        assert_eq!(
            summary(&engine, &first.id).status.as_deref(),
            Some("streaming")
        );
        engine
            .stop_chat(&parent.turns.last().unwrap().run_id)
            .unwrap();
    };
    tokio::time::timeout(Duration::from_secs(3), async {
        tokio::select! {
            _ = &mut parent_request => panic!("parent finished early"),
            _ = &mut child_request => panic!("child finished early"),
            _ = control => (),
        }
        let parent = parent_request.await.unwrap();
        assert_eq!(parent.turns.last().unwrap().status, "stopped");
        assert_eq!(parent.turns.last().unwrap().text, "partial");
        engine.update_chat(&parent.id, ChatChange::Delete).unwrap();
        let child = engine.load_chat(&other.id).unwrap();
        assert!(summary(&engine, &child.id).selected);
        assert_eq!(child.turns[0].status, "streaming");
        engine.stop_chat(&child.turns[0].run_id).unwrap();
        let child = child_request.await.unwrap();
        assert_eq!(child.turns[0].status, "stopped");
        assert_eq!(child.turns[0].text, "partial");
        assert_eq!(stalled.calls.lock().unwrap().len(), 2);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn retry_after_switching_back_keeps_later_exclusions_from_an_inherited_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let a = add(&engine, "First");
    let b = add(&engine, "Second");
    let fake = Fake::default();
    let source = send(&engine, &fake, input(&a, None, "Inherited private text")).await;
    let branch = fork(&engine, &source, 0, "assistant");
    let first = send(&engine, &fake, input(&a, Some(&branch), "First turn")).await;
    let next = input(&b, Some(&first), "Switch");
    let review = engine.prepare_chat(&next).unwrap().unwrap();
    let excluded = vec![review.history[0].id.clone()];
    let second = engine
        .execute(next, Some(review), excluded, |_| {}, &fake)
        .await
        .unwrap();
    let back = input(&a, Some(&second), "Switch back");
    let review = engine.prepare_chat(&back).unwrap().unwrap();
    assert!(review
        .history
        .iter()
        .all(|part| part.message.content != "Inherited private text"));
    let current = engine
        .execute(back, Some(review), vec![], |_| {}, &fake)
        .await
        .unwrap();
    assert!(current.turns[0].prompt_excluded);
    let mut retry = input(&a, Some(&current), "First turn");
    retry.replace = Some(first.turns[1].run_id.clone());
    assert!(engine.prepare_chat(&retry).unwrap().is_none());
    let retried = send(&engine, &fake, retry).await;
    assert_eq!(contents(&fake, 4), ["partial answer", "First turn"]);
    assert!(retried.turns[0].prompt_excluded);
}

#[tokio::test]
async fn explicit_selection_atomically_reveals_unarchived_ancestors_but_restart_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Studio");
    let root = send(&engine, &Fake::default(), input(&account, None, "Plan")).await;
    let archived = child(&engine, &root.id);
    let parent = child(&engine, &archived.id);
    let leaf = child(&engine, &parent.id);
    let other = child(&engine, &root.id);
    engine
        .update_chat(&archived.id, ChatChange::Archive { value: true })
        .unwrap();
    engine
        .connection()
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER deny_expand BEFORE UPDATE OF expanded ON conversations
         BEGIN SELECT RAISE(ABORT,'write failed'); END;",
        )
        .unwrap();
    assert!(engine.select_chat(Some(&leaf.id)).is_err());
    assert!(summary(&engine, &root.id).selected);
    engine
        .connection()
        .unwrap()
        .execute_batch("DROP TRIGGER deny_expand")
        .unwrap();

    engine.select_chat(Some(&leaf.id)).unwrap();
    assert!(summary(&engine, &root.id).expanded);
    assert!(summary(&engine, &parent.id).expanded);
    for chat in [&archived, &leaf, &other] {
        assert!(!summary(&engine, &chat.id).expanded);
    }
    engine
        .update_chat(&parent.id, ChatChange::Expand { value: false })
        .unwrap();
    drop(engine);
    let engine = launch(&dir);
    assert!(summary(&engine, &leaf.id).selected);
    engine.load_chat(&leaf.id).unwrap();
    assert!(!summary(&engine, &parent.id).expanded);
}
