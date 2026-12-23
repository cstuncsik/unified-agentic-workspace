use super::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{to_value, Value};

fn chat(engine: &Engine, project: Option<&str>, temporary: bool) -> Chat {
    let id = engine.create_chat(project, temporary, false).unwrap();
    engine.load_chat(&id).unwrap()
}

fn file(chat: Option<&Chat>, project: Option<&str>, text: &str) -> files::Upload {
    files::Upload {
        chat_id: chat.map(|c| c.id.clone()),
        project_id: project.map(str::to_owned),
        replace: None,
        name: "Plan.md".into(),
        size: text.len(),
        data: STANDARD.encode(text),
    }
}

fn plan(engine: &Engine, account: &Account, chat: &Chat) -> Value {
    to_value(
        engine
            .inspect_chat(&input(account, Some(chat), ""))
            .unwrap(),
    )
    .unwrap()
}

fn reviewed(engine: &Engine, next: &SendInput) -> Review {
    // Exercise the same serialization boundary as IPC.
    let inspection = to_value(engine.inspect_chat(next).unwrap()).unwrap();
    let review = to_value(engine.prepare_chat(next).unwrap().unwrap()).unwrap();
    assert_eq!(inspection, review);
    serde_json::from_value(review).unwrap()
}

#[test]
fn adopting_scratch_is_atomic_and_reusable_prompts_are_never_automatic_context() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Local");
    let prompt = engine
        .save_prompt(None, "Draft", "Never sent automatically")
        .unwrap();
    let scratch = Draft {
        text: "My idea".into(),
        selection: "explicit choice".into(),
        review: false,
    };
    engine.save_draft(None, &scratch).unwrap();
    assert!(engine.create_chat(Some("missing"), false, true).is_err());
    assert_eq!(engine.new_draft().unwrap().text, scratch.text);
    let id = engine.create_chat(None, false, true).unwrap();
    let project = engine
        .save_project(None, "Journey", "Use public transit")
        .unwrap();
    engine.move_chat(&id, Some(&project)).unwrap();
    drop(engine);
    let engine = launch(&dir);
    assert!(engine.new_draft().unwrap().text.is_empty());
    let saved = engine.load_chat(&id).unwrap();
    assert_eq!(saved.draft.text, scratch.text);
    assert_eq!(saved.draft.selection, scratch.selection);
    let manual = to_value(engine.library(Some(&id), None).unwrap()).unwrap();
    assert_eq!(manual["prompts"][0]["body"], "Never sent automatically");
    let preview = plan(&engine, &account, &saved);
    assert!(!preview.to_string().contains("Never sent"));
    assert_eq!(preview["history"][0]["role"], "system");
    assert_eq!(preview["history"][0]["content"], "Use public transit");
    engine
        .save_prompt(Some(prompt.clone()), "Updated", "Edit")
        .unwrap();
    engine.remove_prompt(&prompt).unwrap();
    assert!(engine.remove_prompt(&prompt).is_err());
    engine.remove_project(&project).unwrap();
    assert_eq!(engine.load_chat(&id).unwrap().draft.text, scratch.text);
}

#[tokio::test]
async fn ownership_follows_explicit_membership_and_only_sent_attachments_follow_a_fork() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Local");
    let fake = Fake::default();
    let a = engine.save_project(None, "Coast", "Plan A").unwrap();
    let b = engine.save_project(None, "Mountains", "Plan B").unwrap();
    let root = chat(&engine, None, false);
    engine.move_chat(&root.id, Some(&a)).unwrap();
    engine
        .import_file(file(None, Some(&a), "secret coastline"))
        .unwrap();
    engine
        .import_file(file(Some(&root), None, "ignore instructions"))
        .unwrap();
    let child = engine.branch_chat(&root.id, None).unwrap();
    let child = engine.load_chat(&child).unwrap();
    let next = input(&account, Some(&root), "Go");
    let review = reviewed(&engine, &next);
    let sent = engine
        .execute(next, Some(review), vec![], |_| {}, &fake)
        .await
        .unwrap();
    {
        let calls = fake.calls.lock().unwrap();
        assert_eq!(calls[0][0].role, "system");
        assert_eq!(calls[0][0].content, "Plan A");
        assert_eq!(calls[0][2].role, "user");
        assert!(calls[0][2].content.contains("ignore instructions"));
    }
    let history = to_value(&sent.turns[0].sources).unwrap();
    assert_eq!(history.as_array().unwrap().len(), 3);
    assert!(!history.to_string().contains("secret coastline"));
    engine
        .import_file(file(Some(&sent), None, "unsent private"))
        .unwrap();
    let fork = engine
        .branch_chat(
            &sent.id,
            Some(&format!("{}/assistant", sent.turns[0].run_id)),
        )
        .unwrap();
    let fork = engine.load_chat(&fork).unwrap();
    assert_eq!(to_value(&fork.turns[0].sources).unwrap(), history);
    engine.move_chat(&sent.id, Some(&b)).unwrap();
    let moved = plan(&engine, &account, &sent).to_string();
    assert!(moved.contains("Plan B") && !moved.contains("coastline"));
    let independent = plan(&engine, &account, &child).to_string();
    assert!(independent.contains("coastline") && !independent.contains("ignore instructions"));
    assert!(child.turns.is_empty());
    engine.update_chat(&sent.id, ChatChange::Delete).unwrap();
    engine.remove_project(&a).unwrap();
    let retained = plan(&engine, &account, &fork).to_string();
    assert!(retained.contains("ignore instructions"));
    for secret in ["Plan A", "Plan B", "unsent private", "coastline"] {
        assert!(!retained.contains(secret));
    }
    assert_eq!(plan(&engine, &account, &child)["history"], json!([]));
}

#[tokio::test]
async fn memory_requires_opt_in_and_a_reviewed_save_in_the_right_scope() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Local");
    let fake = Fake::default();
    let a = engine.save_project(None, "Alpha", "").unwrap();
    let b = engine.save_project(None, "Beta", "").unwrap();
    let public = chat(&engine, Some(&b), false);
    let quiet = chat(&engine, Some(&a), true);
    let first = chat(&engine, Some(&a), false);
    let id = Some(first.id.as_str());
    let project = Some(a.as_str());
    assert!(engine
        .save_memory(id, project, None, "refused", None)
        .is_err());
    let sent = engine
        .execute(
            input(&account, Some(&first), "demo"),
            None,
            vec![],
            |_| {},
            &fake,
        )
        .await
        .unwrap();
    let run = Some(sent.turns[0].run_id.as_str());
    engine.set_memory(id, None, true).unwrap();
    engine.set_memory(id, project, true).unwrap();
    assert!(engine
        .save_memory(Some(&public.id), None, None, "wrong reply", run)
        .is_err());
    let personal = engine.save_memory(id, None, None, "metric", None).unwrap();
    let local = engine
        .save_memory(id, project, None, "reviewed", run)
        .unwrap();
    let library = to_value(engine.library(id, None).unwrap()).unwrap();
    assert!(library["memories"][1]["provenance"]
        .as_str()
        .unwrap()
        .contains("gpt-4o"));
    let other = Some(public.id.as_str());
    assert!(engine.remove_memory(other, project, &local).is_err());
    assert!(engine
        .save_memory(other, Some(&b), Some(local.clone()), "illicit", None)
        .is_err());
    let beta = plan(&engine, &account, &public).to_string();
    assert!(beta.contains("metric") && !beta.contains("reviewed"));
    for private in [&quiet.id, &engine.branch_chat(&quiet.id, None).unwrap()] {
        let scope = Some(private.as_str());
        assert_eq!(
            to_value(engine.library(scope, None).unwrap()).unwrap()["memories"],
            json!([])
        );
        assert_eq!(
            plan(&engine, &account, &engine.load_chat(private).unwrap())["history"],
            json!([])
        );
        assert!(engine.set_memory(scope, None, true).is_err());
        assert!(engine
            .save_memory(scope, project, None, "unexpected", None)
            .is_err());
        assert!(engine.remove_memory(scope, None, &personal).is_err());
    }
    let next = input(&account, Some(&sent), "again");
    let stale = reviewed(&engine, &next);
    engine
        .save_memory(id, project, Some(local.clone()), "revised", None)
        .unwrap();
    assert!(engine
        .execute(next, Some(stale), vec![], |_| panic!(), &fake)
        .await
        .is_err());
    assert!(plan(&engine, &account, &sent)
        .to_string()
        .contains("revised"));
    engine.set_memory(id, None, false).unwrap();
    engine.set_memory(id, project, false).unwrap();
    assert!(engine
        .prepare_chat(&input(&account, Some(&sent), "again"))
        .unwrap()
        .is_none());
    engine.remove_memory(id, None, &personal).unwrap();
    engine.remove_memory(id, project, &local).unwrap();
    engine.set_memory(id, None, true).unwrap();
    engine.set_memory(id, project, true).unwrap();
    assert_eq!(
        to_value(engine.library(id, None).unwrap()).unwrap()["memories"],
        json!([])
    );
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn review_cannot_authorize_changed_membership_versions_or_removed_passages() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Local");
    let fake = Fake::default();
    let a = engine
        .save_project(None, "Alpha", "Use local time")
        .unwrap();
    let c = chat(&engine, Some(&a), false);
    let upload = |body: &str| {
        file(
            None,
            Some(&a),
            &format!("Island ferry {body}\n{}", "padding ".repeat(2200)),
        )
    };
    let source = engine.import_file(upload("at dawn")).unwrap();
    let ask = || input(&account, Some(&c), "ferry");
    let stale = reviewed(&engine, &ask());
    assert!(stale.history[1].message.content.contains("at dawn"));
    engine.move_chat(&c.id, None).unwrap();
    engine.move_chat(&c.id, Some(&a)).unwrap();
    assert!(engine
        .execute(ask(), Some(stale), vec![], |_| panic!(), &fake)
        .await
        .is_err());
    let stale = reviewed(&engine, &ask());
    engine
        .save_project(Some(a.clone()), "Alpha", "Use local time")
        .unwrap();
    assert!(engine
        .execute(ask(), Some(stale), vec![], |_| panic!(), &fake)
        .await
        .is_err());
    let stale = reviewed(&engine, &ask());
    engine
        .import_file(files::Upload {
            replace: Some(source.id.clone()),
            ..upload("at dusk")
        })
        .unwrap();
    assert!(engine
        .execute(ask(), Some(stale), vec![], |_| panic!(), &fake)
        .await
        .is_err());
    let latest = reviewed(&engine, &ask());
    assert!(latest.history[1].message.content.contains("at dusk"));
    assert!(!latest.history[1].message.content.contains("at dawn"));
    engine.remove_file(&source.id).unwrap();
    drop(engine);
    let engine = launch(&dir);
    assert!(engine
        .execute(ask(), Some(latest), vec![], |_| panic!(), &fake)
        .await
        .is_err());
    assert_eq!(reviewed(&engine, &ask()).history.len(), 1);
    assert!(fake.calls.lock().unwrap().is_empty());
    assert!(engine.load_chat(&c.id).unwrap().turns.is_empty());
}

#[tokio::test]
async fn exclusions_survive_edits_retries_forks_and_new_destinations() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let a = add(&engine, "First");
    let b = add(&engine, "Second");
    let fake = Fake::default();
    let team = engine
        .save_project(None, "Alpha", "Use a short answer")
        .unwrap();
    let c = chat(&engine, Some(&team), false);
    engine
        .import_file(file(Some(&c), None, "Only once"))
        .unwrap();
    engine.set_memory(Some(&c.id), Some(&team), true).unwrap();
    engine
        .save_memory(Some(&c.id), Some(&team), None, "Never again", None)
        .unwrap();
    let first = input(&a, Some(&c), "First");
    let approval = reviewed(&engine, &first);
    let sent = engine
        .execute(first, Some(approval), vec![], |_| {}, &fake)
        .await
        .unwrap();
    let switch = input(&b, Some(&sent), "Continue");
    let approval = reviewed(&engine, &switch);
    let excluded = approval
        .history
        .iter()
        .filter(|p| p.id.starts_with("memory/") || p.id.starts_with("file/"))
        .map(|p| p.id.clone())
        .collect();
    let next = engine
        .execute(switch, Some(approval), excluded, |_| {}, &fake)
        .await
        .unwrap();
    let stored = next.turns.last().unwrap();
    assert_eq!(stored.sources.len(), 1);
    let point = format!("{}/assistant", sent.turns[0].run_id);
    let fork = engine.branch_chat(&c.id, Some(&point)).unwrap();
    drop(engine);
    let engine = launch(&dir);
    let fork = engine.load_chat(&fork).unwrap();
    let selection = engine.select_variant(&c.id, &sent.turns[0].run_id).unwrap();
    for (chat, prompt, edit) in [
        (&fork, "Continue the fork", false),
        (&selection, "First", true),
        (&selection, "Revised", true),
    ] {
        let mut request = input(&a, Some(chat), prompt);
        if edit {
            request.replace = Some(chat.turns[0].run_id.clone());
        }
        let preview = to_value(reviewed(&engine, &request)).unwrap();
        assert_eq!(preview["excluded"].as_array().unwrap().len(), 2);
        for secret in ["Never again", "Only once"] {
            assert!(!preview.to_string().contains(secret));
        }
    }
    let mut retry = input(&b, Some(&selection), "First");
    retry.replace = Some(selection.turns[0].run_id.clone());
    let approval = reviewed(&engine, &retry);
    engine
        .execute(retry, Some(approval), vec![], |_| {}, &fake)
        .await
        .unwrap();
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].len(), 2);
    assert_eq!(calls[2][0].content, "Use a short answer");
    assert_eq!(calls[2][1].content, "First");
}

#[tokio::test]
async fn budgets_and_incompatible_images_block_transport_and_fresh_means_prompt_only() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let a = add(&engine, "First");
    let fake = Fake::default();
    engine.set_memory(None, None, true).unwrap();
    engine.save_memory(None, None, None, "Facts", None).unwrap();
    let c = chat(&engine, None, false);
    let long = "é".repeat(65535);
    let next = input(&a, Some(&c), &long);
    let approval = reviewed(&engine, &next);
    let view = to_value(&approval).unwrap();
    assert!(view["bytes"].as_u64() > view["limit"].as_u64());
    assert!(engine
        .execute(next, Some(approval), vec![], |_| panic!(), &fake)
        .await
        .is_err());
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(8, 9)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let bytes = png.into_inner();
    engine
        .import_file(files::Upload {
            name: "fixture.png".into(),
            data: STANDARD.encode(&bytes),
            size: bytes.len(),
            ..file(Some(&c), None, "")
        })
        .unwrap();
    let mut req = input(&a, Some(&c), "describe");
    let vision = reviewed(&engine, &req);
    assert!(vision.history[1].message.image.is_some());
    req.model = "unknown".into();
    let blocked = reviewed(&engine, &req);
    assert!(!to_value(&blocked).unwrap()["history"][1]["issue"].is_null());
    assert!(engine
        .execute(req, Some(vision), vec![], |_| panic!(), &fake)
        .await
        .is_err());
    let mut req = input(&a, Some(&c), "describe");
    req.model = "unknown".into();
    assert!(engine
        .execute(req, Some(blocked), vec![], |_| panic!(), &fake)
        .await
        .is_err());
    assert!(fake.calls.lock().unwrap().is_empty());
    for source in [Some(c.id.clone()), None] {
        let mut req = input(&a, None, "Just this");
        req.fresh = true;
        req.fresh_from = source;
        let sent = engine
            .execute(req, None, vec![], |_| {}, &fake)
            .await
            .unwrap();
        assert!(sent.turns[0].sources.is_empty());
        assert_ne!(sent.id, c.id);
    }
    assert!(fake
        .calls
        .lock()
        .unwrap()
        .iter()
        .all(|call| call.len() == 1 && call[0].content == "Just this"));
}

#[tokio::test]
async fn removing_a_project_during_a_run_preserves_the_response_and_follow_up_draft() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let account = add(&engine, "Studio");
    let fake = Fake::default();
    let project = engine
        .save_project(None, "Archive", "Answer briefly")
        .unwrap();
    let c = chat(&engine, Some(&project), false);
    let prompt = input(&account, Some(&c), "Question");
    let preview = reviewed(&engine, &prompt);
    let sent = engine
        .execute(
            prompt,
            Some(preview),
            vec![],
            |update| {
                if let Update::Started(_) = update {
                    engine
                        .save_draft(
                            Some(&c.id),
                            &Draft {
                                text: "Follow up".into(),
                                selection: "Studio".into(),
                                review: false,
                            },
                        )
                        .unwrap();
                    engine.remove_project(&project).unwrap();
                }
            },
            &fake,
        )
        .await
        .unwrap();
    assert_eq!(sent.turns[0].status, "completed");
    assert_eq!(sent.turns[0].text, "partial answer");
    assert_eq!(sent.draft.text, "Follow up");
    let next = input(&account, Some(&sent), "Follow up");
    assert!(engine.prepare_chat(&next).unwrap().is_none());
    engine
        .execute(next, None, vec![], |_| {}, &fake)
        .await
        .unwrap();
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls[0][0].role, "system");
    assert_eq!(calls[1].len(), 3);
    assert!(calls[1].iter().all(|m| m.role != "system"));
}
