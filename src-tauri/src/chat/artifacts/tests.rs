use super::*;
use crate::{
    chat::{store, ChatChange, Usage},
    engine::Profile,
};
use std::sync::Barrier;

fn launch(dir: &tempfile::TempDir) -> Engine {
    Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap()
}

fn reply(engine: &Engine, chat: &str, run: &str, text: &str) {
    let db = engine.connection().unwrap();
    let destination = serde_json::json!({
        "accountId":"removed","accountName":"Home","revision":7,
        "provider":"openAi","endpoint":"http://localhost:7777","model":run,"reasoning":null
    });
    db.execute(
        "INSERT INTO runs(id,conversation_id,destination,context,status,usage,created_at)
                VALUES(?1,?2,?3,'[]','completed',?4,'now')",
        params![
            run,
            chat,
            destination.to_string(),
            store::json(&Usage::default()).unwrap()
        ],
    )
    .unwrap();
    store::part(&db, run, "user", "Prompt").unwrap();
    store::part(&db, run, "assistant", text).unwrap();
    db.execute("UPDATE conversations SET head=?2 WHERE id=?1", [chat, run])
        .unwrap();
}

#[test]
fn extracts_complete_fences_preserving_source_bytes_and_markdown_examples() {
    let text = "Dashboard\r\n```jsx\r\nconst port = '海';   \r\n\r\n```\r\nDone.";
    assert_eq!(
        messages::source(text, "react"),
        "const port = '海';   \r\n\r\n"
    );
    assert_eq!(messages::source(text, "markdown"), text);
    assert_eq!(
        messages::source("~~~~md\n# Port\n```x\n1\n```\n~~~~", "markdown"),
        "# Port\n```x\n1\n```\n"
    );
    let incomplete = "  ```svg\n<svg>";
    assert_eq!(messages::source(incomplete, "svg"), incomplete);
}

#[test]
fn competing_saves_keep_both_sources_and_select_only_the_winner() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let chat = e.create_chat(None, false, false).unwrap();
    let doc = e
        .create_document(&chat, "  Guide  ", Format::Markdown, None)
        .unwrap();
    assert_eq!(doc.summary.title, "Guide");
    let (id, base) = (&doc.summary.id, &doc.summary.selected);
    let barrier = Barrier::new(2);
    std::thread::scope(|scope| {
        let (barrier, e, chat) = (&barrier, &e, chat.as_str());
        for source in ["First", "Second"] {
            scope.spawn(move || {
                barrier.wait();
                e.save_document(chat, id, base, source, 0).unwrap();
            });
        }
    });
    let saved = e.load_document(&chat, id).unwrap();
    assert_eq!(saved.revisions.len(), 3);
    assert_ne!(saved.revisions[1].source, saved.revisions[2].source);
    assert_eq!(saved.summary.selected, saved.revisions[1].id);
    assert!(!saved.revisions[1].conflict);
    assert!(saved.revisions[2].conflict);
    assert_eq!(saved.revisions[2].base.as_ref(), Some(base));
    let db = e.connection().unwrap();
    assert!(db
        .execute("UPDATE artifact_revisions SET source='replacement'", [])
        .is_err());
    assert!(db
        .execute("DELETE FROM artifact_revisions WHERE number=3", [])
        .is_err());
}

#[test]
fn stale_drafts_cannot_erase_a_newer_edit_and_restore_appends_without_rebasing_it() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let chat = e.create_chat(None, false, false).unwrap();
    let doc = e
        .create_document(&chat, "Notes", Format::Code, None)
        .unwrap();
    let (id, base) = (&doc.summary.id, &doc.summary.selected);
    let version = e
        .save_document_draft(&chat, id, base, Some("unfinished"), 0)
        .unwrap();
    assert!(e.save_document_draft(&chat, id, base, None, 0).is_err());
    let conflict = e.save_document(&chat, id, base, "concurrent", 0).unwrap();
    assert_eq!(conflict.draft.as_deref(), Some("unfinished"));
    assert_eq!(&conflict.summary.selected, base);
    assert!(conflict.revisions[1].conflict);
    let proposed = &conflict.revisions[1].id;
    assert!(e.restore_document(&chat, id, proposed, base, 0).is_err());
    let restored = e
        .restore_document(&chat, id, proposed, base, version)
        .unwrap();
    assert_eq!(restored.summary.selected, restored.revisions[2].id);
    assert_eq!(restored.revisions[2].source, "concurrent");
    assert_eq!(restored.revisions[2].kind, "restore");
    assert_eq!(restored.revisions[2].base.as_ref(), Some(proposed));
    assert!(e.restore_document(&chat, id, base, base, version).is_err());
    drop(e);
    let e = launch(&dir);
    let recovered = e.load_document(&chat, id).unwrap();
    assert_eq!(recovered.draft.as_deref(), Some("unfinished"));
    assert_eq!(recovered.draft_base.as_ref(), Some(base));
    let saved = e
        .save_document(&chat, id, base, "unfinished", version)
        .unwrap();
    assert!(saved.draft.is_none());
    assert_eq!(saved.summary.selected, restored.summary.selected);
    assert_eq!(saved.revisions[3].source, "unfinished");
    assert!(saved.revisions[3].conflict);
}

#[test]
fn model_can_advance_only_a_clean_unchanged_base_and_never_truncates() {
    let dir = tempfile::tempdir().unwrap();
    let engine = launch(&dir);
    let chat = engine.create_chat(None, false, false).unwrap();
    let doc = engine
        .create_document(&chat, "Board", Format::React, None)
        .unwrap();
    let (id, base) = (&doc.summary.id, &doc.summary.selected);
    let seal = |run: &str, from: &str, text: &str| {
        reply(&engine, &chat, run, text);
        {
            let mut db = engine.connection().unwrap();
            let tx = db.transaction().unwrap();
            propose(&tx, run, id, from, text).unwrap();
            tx.commit().unwrap();
        }
        engine.load_document(&chat, id).unwrap()
    };
    let first = seal("current", base, "clean");
    let head = &first.summary.selected;
    assert_eq!(head, &first.revisions[1].id);
    let late = seal("late", base, "late");
    assert_eq!(&late.summary.selected, head);
    assert!(late.revisions[2].conflict);
    engine
        .save_document_draft(&chat, id, head, Some("unsaved"), 0)
        .unwrap();
    let dirty = seal("dirty", head, "other");
    assert_eq!(&dirty.summary.selected, head);
    assert!(dirty.revisions[3].conflict);
    assert_eq!(dirty.draft.as_deref(), Some("unsaved"));
    let oversize = seal("large", head, &"x".repeat(MAX_SOURCE + 1));
    assert_eq!(oversize.revisions.len(), 4);
    let empty = seal("blank", head, "  ");
    assert_eq!(empty.revisions.len(), 4);
}

#[test]
fn visible_variants_and_nested_forks_pin_only_generated_versions_and_never_follow_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let chat = e.create_chat(None, false, false).unwrap();
    reply(&e, &chat, "one", "first");
    reply(&e, &chat, "two", "second");
    assert!(e
        .create_document(&chat, "Demo", Format::Html, Some("one"))
        .is_err());
    let original = e
        .create_document(&chat, "Demo", Format::Html, Some("two"))
        .unwrap();
    let (id, base) = (&original.summary.id, &original.summary.selected);
    let link = &original.summary.links[0];
    assert_eq!(link.run_id, "two");
    assert_eq!(&link.revision_id, base);
    assert_eq!(
        original.revisions[0].destination.as_ref().unwrap().model,
        "two"
    );
    let local = e.save_document(&chat, id, base, "edited", 0).unwrap();
    e.save_document_draft(
        &chat,
        id,
        &local.summary.selected,
        Some("draft"),
        local.draft_version,
    )
    .unwrap();
    let prompt = e.branch_chat(&chat, Some("two/user")).unwrap();
    assert!(e.list_documents(&prompt).unwrap().is_empty());
    let fork = e.branch_chat(&chat, Some("two/assistant")).unwrap();
    let nested = e.branch_chat(&fork, Some("two/assistant")).unwrap();
    e.select_variant(&chat, "one").unwrap();
    let other = e.branch_chat(&chat, Some("one/assistant")).unwrap();
    assert!(e.list_documents(&other).unwrap().is_empty());
    e.update_chat(&chat, ChatChange::Delete).unwrap();
    e.update_chat(&fork, ChatChange::Delete).unwrap();
    let snapshot = e.load_document(&nested, id).unwrap();
    assert!(snapshot.draft.is_none());
    assert_eq!(snapshot.revisions.len(), 1);
    assert_eq!(snapshot.revisions[0].source, "second");
    assert!(snapshot.revisions[0].origin_local);
    assert_eq!(&snapshot.summary.selected, base);
    assert!(share(
        &e.connection().unwrap(),
        &nested,
        id,
        &local.summary.selected
    )
    .is_err());
    let inherited = e
        .create_document(&nested, "Copy", Format::Markdown, Some("two"))
        .unwrap();
    assert_eq!(inherited.revisions[0].source, "second");
    assert!(e
        .create_document(&prompt, "Copy", Format::Code, Some("two"))
        .is_err());
}

#[test]
fn pin_from_another_variant_keeps_attribution_without_linking_outside_the_fork() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let chat = e.create_chat(None, false, false).unwrap();
    reply(&e, &chat, "origin", "Selected source");
    let doc = e
        .create_document(&chat, "Guide", Format::Markdown, Some("origin"))
        .unwrap();
    let id = &doc.summary.id;
    reply(&e, &chat, "sibling", "Other variant");
    reply(&e, &chat, "followup", "Revision");
    let sources = serde_json::json!([{
        "kind":"artifact","label":"Guide","artifactId":id,
        "sourceId":doc.summary.selected,"version":1,"digest":""
    }]);
    e.connection()
        .unwrap()
        .execute(
            "UPDATE runs SET parent='sibling',sources=?1 WHERE id='followup'",
            [sources.to_string()],
        )
        .unwrap();
    assert!(e.load_document(&chat, id).unwrap().revisions[0].origin_local);
    let fork = e.branch_chat(&chat, Some("followup/user")).unwrap();
    let snapshot = e.load_document(&fork, id).unwrap();
    let preserved = &snapshot.revisions[0];
    assert_eq!(preserved.run_id.as_deref(), Some("origin"));
    assert_eq!(preserved.destination.as_ref().unwrap().model, "origin");
    assert_eq!(preserved.source, "Selected source");
    assert!(!preserved.origin_local);
}

#[test]
fn archive_moves_and_project_removal_do_not_change_ownership() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let p = e.save_project(None, "Project", "").unwrap();
    let chat = e.create_chat(None, false, false).unwrap();
    let other = e.create_chat(Some(&p), false, false).unwrap();
    let temporary = e.create_chat(None, true, false).unwrap();
    let doc = e
        .create_document(&chat, "Graph", Format::Mermaid, None)
        .unwrap();
    let (id, base) = (&doc.summary.id, &doc.summary.selected);
    e.save_document_draft(&chat, id, base, Some("sensitive"), 0)
        .unwrap();
    e.move_chat(&chat, Some(&p)).unwrap();
    e.update_chat(&chat, ChatChange::Archive { value: true })
        .unwrap();
    for unrelated in [&other, &temporary] {
        assert!(e.list_documents(unrelated).unwrap().is_empty());
        assert!(e.load_document(unrelated, id).is_err());
        assert!(e.save_document_draft(unrelated, id, base, None, 1).is_err());
        assert!(e.save_document(unrelated, id, base, "replace", 1).is_err());
        assert!(e.restore_document(unrelated, id, base, base, 1).is_err());
        assert!(share(&e.connection().unwrap(), unrelated, id, base).is_err());
    }
    e.remove_project(&p).unwrap();
    let list = store::json(&e.list_documents(&chat).unwrap()).unwrap();
    assert!(!list.contains("sensitive"));
    assert_eq!(
        e.load_document(&chat, id).unwrap().draft.as_deref(),
        Some("sensitive")
    );
    e.update_chat(&chat, ChatChange::Delete).unwrap();
    assert!(e.list_documents(&chat).unwrap().is_empty());
}

#[test]
fn validates_format_title_source_size_and_draft_base_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let chat = e.create_chat(None, true, false).unwrap();
    assert!(serde_json::from_str::<Format>("\"shell\"").is_err());
    for title in ["   ", "Two\nlines", &"a".repeat(101)] {
        assert!(e.create_document(&chat, title, Format::Code, None).is_err());
    }
    let doc = e.create_document(&chat, "Icon", Format::Svg, None).unwrap();
    let (id, base) = (&doc.summary.id, &doc.summary.selected);
    assert!(e
        .save_document_draft(&chat, id, "missing", Some("source"), 0)
        .is_err());
    for invalid in ["secret\0source", &"é".repeat(MAX_SOURCE / 2 + 1)] {
        let err = e
            .save_document_draft(&chat, id, base, Some(invalid), 0)
            .unwrap_err();
        assert!(!err.contains(invalid));
        assert!(e.save_document(&chat, id, base, invalid, 0).is_err());
    }
    let doc = e.load_document(&chat, id).unwrap();
    assert_eq!(doc.revisions.len(), 1);
    assert_eq!(doc.draft_version, 0);
}
