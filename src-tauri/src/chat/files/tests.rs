use super::*;
use crate::engine::Profile;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use tempfile::{tempdir, TempDir};

fn open(dir: &TempDir) -> Engine {
    Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap()
}

fn fixture() -> (TempDir, Engine) {
    let dir = tempdir().unwrap();
    let engine = open(&dir);
    engine
        .connection()
        .unwrap()
        .execute_batch(
            "INSERT INTO projects(id,name,instructions) VALUES('p','First',''),('q','Second','');
         INSERT INTO conversations(id,updated_at,project_id) VALUES
             ('a','now','p'),('b','now','q'),('child','now','p'),('fork','now',NULL);",
        )
        .unwrap();
    (dir, engine)
}

fn upload(name: &str, bytes: &[u8]) -> Upload {
    Upload {
        chat_id: Some("a".into()),
        project_id: None,
        replace: None,
        name: name.into(),
        size: bytes.len(),
        data: STANDARD.encode(bytes),
    }
}

fn pdf(departure: &str) -> Upload {
    use lopdf::{dictionary, Document, Stream};
    let mut doc = Document::with_version("1.4");
    let pages = doc.new_object_id();
    let font = doc.add_object(dictionary! {
        "Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Helvetica",
    });
    let mut kids = Vec::new();
    for label in ["Visitor centre hours", departure] {
        let content = doc.add_object(Stream::new(
            dictionary! {},
            format!("BT /F1 12 Tf 60 720 Td ({label}) Tj ET").into_bytes(),
        ));
        let page = doc.add_object(dictionary! {
            "Type"=>"Page", "Parent"=>pages, "Contents"=>content,
            "MediaBox"=>vec![0.into(),0.into(),612.into(),792.into()],
            "Resources"=>dictionary!{ "Font"=>dictionary!{"F1"=>font} },
        });
        kids.push(page.into());
    }
    doc.objects.insert(
        pages,
        dictionary! {
            "Type"=>"Pages", "Kids"=>kids, "Count"=>2,
        }
        .into(),
    );
    let root = doc.add_object(dictionary! { "Type"=>"Catalog", "Pages"=>pages });
    doc.trailer.set("Root", root);
    doc.compress();
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    Upload {
        chat_id: None,
        project_id: Some("p".into()),
        ..upload("Route.pdf", &bytes)
    }
}

const QUERY: &str = "When does the island ferry leave?";

fn excerpts(engine: &Engine) -> Vec<retrieval::Excerpt> {
    context(&engine.connection().unwrap(), "a", Some("p"), QUERY).unwrap()
}

fn count(engine: &Engine, table: &str) -> usize {
    engine
        .connection()
        .unwrap()
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn pdf_revocation_precedes_parsing_and_old_workers_cannot_publish() {
    let (dir, engine) = fixture();
    let initial = engine.import_file(pdf("Island ferry at dawn")).unwrap();
    assert_eq!(initial.status, "ready");
    assert_eq!(initial.hash.len(), 64);
    let found = excerpts(&engine);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].location, "Page 2");
    assert_eq!(found[0].content, "Island ferry at dawn");

    let replacing = Upload {
        replace: Some(initial.id.clone()),
        ..pdf("Island ferry at noon")
    };
    let mut worker = begin(&engine.connection().unwrap(), &replacing).unwrap();
    let pending = excerpts(&engine);
    assert_eq!(pending[0].source.status, "processing");
    assert!(pending[0].issue.is_some());
    assert!(pending[0].content.is_empty());
    assert_eq!(
        count(&engine, "file_index WHERE file_index MATCH 'dawn'"),
        0
    );
    assert_eq!(count(&engine, "file_blobs"), 0);

    let latest = engine
        .import_file(Upload {
            replace: Some(initial.id.clone()),
            ..pdf("Island ferry at dusk")
        })
        .unwrap();
    assert_eq!(latest.version, 3);
    assert_ne!(latest.hash, initial.hash);
    let result = extract::process(&mut worker, replacing.data);
    assert!(publish(&mut engine.connection().unwrap(), &worker, result).is_err());
    assert_eq!(count(&engine, "file_blobs"), 1);
    assert_eq!(excerpts(&engine)[0].content, "Island ferry at dusk");
    drop(engine);
    let engine = open(&dir);
    assert_eq!(excerpts(&engine)[0].content, "Island ferry at dusk");
    engine.remove_file(&latest.id).unwrap();
    drop(engine);
    let engine = open(&dir);
    assert!(excerpts(&engine).is_empty());
    assert_eq!(count(&engine, "file_passages"), 0);
    assert_eq!(count(&engine, "file_blobs"), 0);
}

#[test]
fn interrupted_malformed_and_oversized_replacements_never_fall_back() {
    let (dir, engine) = fixture();
    let target = engine.import_file(pdf("Island ferry at dawn")).unwrap();
    let replacement = || Upload {
        replace: Some(target.id.clone()),
        ..pdf("Replacement")
    };
    for invalid in [
        Upload {
            data: STANDARD.encode(b"%PDF-test"),
            size: 9,
            ..replacement()
        },
        Upload {
            data: String::new(),
            size: extract::MAX_BYTES + 1,
            ..replacement()
        },
        Upload {
            data: "not base64".into(),
            ..replacement()
        },
    ] {
        let failed = engine.import_file(invalid).unwrap();
        assert_eq!(failed.status, "failed");
        assert!(!failed.error.unwrap().contains("test"));
        assert!(excerpts(&engine)[0].issue.is_some());
        assert_eq!(count(&engine, "file_passages"), 0);
        let mut valid = pdf("Island ferry at dawn");
        valid.replace = Some(target.id.clone());
        engine.import_file(valid).unwrap();
    }
    begin(&engine.connection().unwrap(), &replacement()).unwrap();
    drop(engine);
    let engine = open(&dir);
    assert_eq!(excerpts(&engine)[0].source.status, "failed");
    assert_eq!(
        count(&engine, "file_index WHERE file_index MATCH 'dawn'"),
        0
    );
    let mut removed = begin(&engine.connection().unwrap(), &replacement()).unwrap();
    engine.remove_file(&target.id).unwrap();
    let result = extract::process(&mut removed, replacement().data);
    assert!(publish(&mut engine.connection().unwrap(), &removed, result).is_err());
    assert_eq!(count(&engine, "file_blobs"), 0);
}

#[test]
fn live_membership_and_single_chat_ownership_bound_direct_and_indexed_access() {
    let (_dir, engine) = fixture();
    let project = engine.import_file(pdf("Island ferry at dawn")).unwrap();
    let chat = engine
        .import_file(upload("/tmp/private.rs", b"first\nsecond"))
        .unwrap();
    assert_eq!(chat.name, "private.rs");
    assert_eq!(chat.mode, "direct");
    assert_eq!(excerpts(&engine)[1].location, "Lines 1–2");
    let wrong_owner = Upload {
        replace: Some(project.id),
        ..upload("test.txt", b"bad")
    };
    assert!(engine.import_file(wrong_owner).is_err());
    {
        let db = engine.connection().unwrap();
        assert!(context(&db, "b", Some("p"), QUERY).is_err());
        assert!(context(&db, "b", Some("q"), QUERY).unwrap().is_empty());
        let shared = context(&db, "child", Some("p"), QUERY).unwrap();
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].content, "Island ferry at dawn");
        let missing = context(&db, "child", Some("p"), "OR * NEAR(x) ?").unwrap();
        assert!(missing[0].issue.is_some());
    }
    engine.move_chat("a", Some("q")).unwrap();
    {
        let db = engine.connection().unwrap();
        let moved = context(&db, "a", Some("q"), QUERY).unwrap();
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].content, "first\nsecond");
    }
    engine.remove_project("p").unwrap();
    assert_eq!(count(&engine, "file_blobs"), 1);
    assert_eq!(count(&engine, "file_passages"), 0);
}

#[test]
fn indexed_utf8_code_has_distinct_locations_and_bounded_results() {
    let (_dir, engine) = fixture();
    let text = "ferry 河岸 ".repeat(3000);
    let source = engine
        .import_file(upload("large.md", text.as_bytes()))
        .unwrap();
    assert_eq!(source.mode, "search");
    let results = excerpts(&engine);
    assert_eq!(results.len(), 4);
    let mut names = std::collections::HashSet::new();
    for result in results {
        assert!(result.location.starts_with("Line 1"));
        assert!(names.insert(result.location));
        assert!(result.content.contains("河岸"));
    }
    let rebuilt: String = engine
        .connection()
        .unwrap()
        .query_row(
            "SELECT group_concat(body,'' ORDER BY id) FROM file_passages",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rebuilt, text);
}

#[test]
fn only_sent_live_versions_are_activated_on_a_fork_and_cleanup_tracks_the_last_copy() {
    let (_dir, engine) = fixture();
    let file = engine
        .import_file(upload("notes.md", "ferry ".repeat(4000).as_bytes()))
        .unwrap();
    let unsent = engine
        .import_file(upload("draft.txt", b"not shared"))
        .unwrap();
    {
        let db = engine.connection().unwrap();
        db.execute_batch(
            "INSERT INTO runs(id,conversation_id,destination,context,status,usage,created_at)
             VALUES ('run','a','{}','[]','completed','{}','now');",
        )
        .unwrap();
        record(&db, "run", &[&file.id, &file.id]).unwrap();
        fork(&db, "a", "child", &["run"]).unwrap();
        let inherited = list(&db, Some("child"), None).unwrap();
        assert_eq!(inherited.len(), 1);
        assert_eq!(inherited[0].lineage, file.lineage);
        assert_ne!(inherited[0].id, file.id);
    }
    engine.remove_file(&unsent.id).unwrap();
    engine.remove_file(&file.id).unwrap();
    {
        let db = engine.connection().unwrap();
        fork(&db, "a", "fork", &["run"]).unwrap();
        assert!(list(&db, Some("fork"), None).unwrap().is_empty());
        db.execute_batch("DELETE FROM runs; DELETE FROM conversations WHERE id='a'")
            .unwrap();
        assert_eq!(context(&db, "child", Some("p"), QUERY).unwrap().len(), 4);
        db.execute("DELETE FROM conversations WHERE id='child'", [])
            .unwrap();
    }
    assert_eq!(count(&engine, "file_passages"), 0);
    assert_eq!(count(&engine, "file_blobs"), 1);
    engine
        .connection()
        .unwrap()
        .execute("DELETE FROM conversations WHERE id='fork'", [])
        .unwrap();
    assert_eq!(count(&engine, "file_blobs"), 0);
    assert_eq!(count(&engine, "file_refs"), 0);
}

#[test]
fn only_valid_still_images_reach_context_and_metadata_is_stripped() {
    let (_dir, engine) = fixture();
    for (name, fmt) in [
        ("test.png", image::ImageFormat::Png),
        ("clipboard", image::ImageFormat::Png),
        ("test.jpg", image::ImageFormat::Jpeg),
    ] {
        let mut data = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(4, 2)
            .write_to(&mut data, fmt)
            .unwrap();
        data.get_mut().extend_from_slice(b"private-metadata");
        let source = engine.import_file(upload(name, data.get_ref())).unwrap();
        let item = excerpts(&engine).pop().unwrap();
        let image = item.image.unwrap();
        let (head, body) = image.split_once(',').unwrap();
        assert_eq!(head, format!("data:{};base64", source.mime));
        let bytes = STANDARD.decode(body).unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 4);
        assert!(!bytes.ends_with(b"private-metadata"));
    }
    for name in ["test.png", "test.jpg", "test.zip", "test.txt"] {
        let source = engine
            .import_file(upload(name, b"private input\0"))
            .unwrap();
        assert_eq!(source.status, "failed");
        assert!(!source.error.unwrap().contains("private input"));
    }
}

#[test]
fn overload_and_failed_index_writes_revoke_the_source_before_returning() {
    let (_dir, engine) = fixture();
    let source = engine.import_file(pdf("Island ferry at dawn")).unwrap();
    let replacement = || Upload {
        replace: Some(source.id.clone()),
        ..pdf("Island ferry at noon")
    };
    let permits = engine.file_permits.try_acquire_many(2).unwrap();
    let busy = engine.import_file(replacement()).unwrap();
    assert_eq!(busy.status, "failed");
    assert!(excerpts(&engine)[0].content.is_empty());
    assert_eq!(count(&engine, "file_passages"), 0);
    drop(permits);

    assert_eq!(engine.import_file(replacement()).unwrap().status, "ready");
    engine
        .connection()
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER simulate_failure BEFORE INSERT ON file_passages BEGIN
             SELECT RAISE(ABORT,'Synthetic write failure');
         END;",
        )
        .unwrap();
    let failed = engine.import_file(replacement()).unwrap();
    assert_eq!(failed.status, "failed");
    assert!(excerpts(&engine)[0].issue.is_some());
    assert_eq!(count(&engine, "file_passages"), 0);
    assert_eq!(count(&engine, "file_blobs"), 0);
}

#[test]
fn context_limits_report_every_source_and_do_not_truncate_direct_files() {
    let (_dir, engine) = fixture();
    let text = "a".repeat(16 * 1024);
    for index in 0..33 {
        engine
            .import_file(upload(&format!("file-{index}.txt"), text.as_bytes()))
            .unwrap();
    }
    let result = excerpts(&engine);
    assert_eq!(result.len(), 33);
    assert!(result[..32].iter().all(|r| r.content == text));
    assert!(result[32].content.is_empty());
    assert!(result[32].issue.is_some());
    engine
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO exclusions VALUES('a',?1)",
            [format!("file/{}", result[0].source.lineage)],
        )
        .unwrap();
    let filtered = excerpts(&engine);
    assert!(filtered[0].source.excluded);
    assert!(filtered[0].content.is_empty());
    assert!(filtered[1..].iter().all(|r| r.content == text));
}

#[test]
fn project_exclusions_are_specific_to_the_current_chat_and_hidden_in_settings() {
    let (_dir, engine) = fixture();
    let indexed = engine.import_file(pdf("Island ferry at dawn")).unwrap();
    let direct = engine
        .import_file(Upload {
            chat_id: None,
            project_id: Some("p".into()),
            ..upload("Label.md", b"Private detail")
        })
        .unwrap();
    assert!(!direct.excluded);
    assert_eq!(indexed.excluded_passages, 0);
    let db = engine.connection().unwrap();
    db.execute(
        "INSERT INTO exclusions VALUES('a',?1),('a',?2),('child',?3)",
        params![
            format!("passage/{}/Page 2", indexed.lineage),
            format!("file/{}", direct.lineage),
            "other"
        ],
    )
    .unwrap();
    let current = list(&db, Some("a"), Some("p")).unwrap();
    assert_eq!(current[0].excluded_passages, 1);
    assert!(current[1].excluded);
    let hidden = context(&db, "a", Some("p"), QUERY).unwrap();
    assert!(hidden[1].content.is_empty());
    for chat in [Some("child"), None] {
        let other = list(&db, chat, Some("p")).unwrap();
        assert_eq!(other.len(), 2);
        assert_eq!(other[0].excluded_passages, 0);
        assert!(!other[1].excluded);
    }
}
