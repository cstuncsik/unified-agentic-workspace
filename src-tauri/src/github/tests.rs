use super::*;
use crate::{engine::Profile, providers::fixture};
use serde_json::{json, Value};
use std::process::Command;
use tempfile::TempDir;

const TOKEN: &str = "dummy-github-credential";
const CHAT: &str = "linked-chat";
const URL: &str = "https://github.com/uaw/showcase/pull/42";

struct Test {
    dir: TempDir,
    engine: Engine,
    checkout: String,
}
fn git(dir: &TempDir, args: &[&str]) {
    assert!(Command::new("git")
        .current_dir(dir.path().join("checkout"))
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" }
        )
        .output()
        .unwrap()
        .status
        .success());
}
impl Test {
    fn setup() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap();
        let repo = dir.path().join("checkout");
        std::fs::create_dir(&repo).unwrap();
        git(&dir, &["init", "--initial-branch=add/notes"]);
        git(
            &dir,
            &["remote", "add", "origin", "git@github.com:Ana/showcase.git"],
        );
        git(
            &dir,
            &[
                "remote",
                "add",
                "upstream",
                "https://github.com/UAW/showcase",
            ],
        );
        db(&engine)
            .unwrap()
            .execute(
                "INSERT INTO conversations(id,updated_at) VALUES(?1,'now')",
                [CHAT],
            )
            .unwrap();
        let checkout = checkouts::attach(&engine, CHAT, repo.to_str().unwrap())
            .unwrap()
            .id;
        save(&engine, Some(("ana", TOKEN))).unwrap();
        Self {
            dir,
            engine,
            checkout,
        }
    }
    async fn request(
        &self,
        part: Part,
        manual: Option<&str>,
        status: u16,
        value: Value,
    ) -> Result<Pull, String> {
        let (origin, server) = fixture(status, &value.to_string());
        let result = refresh(
            &self.engine,
            origin,
            CHAT.into(),
            &self.checkout,
            part,
            manual.map(|v| Target::parse(v).unwrap()),
        )
        .await;
        let wire = server.join().unwrap();
        assert!(wire.contains("authorization: Bearer dummy-github-credential"));
        assert!(wire.contains("x-github-api-version: 2026-03-10"));
        assert!(wire.starts_with(match part {
            Part::Pull if value.is_array() =>
                "GET /v1/repos/uaw/showcase/pulls?head=ana%3Aadd%2Fnotes&state=all&per_page=100 ",
            Part::Pull => "GET /v1/repos/uaw/showcase/pulls/42",
            Part::Reviews => "GET /v1/repos/uaw/showcase/pulls/42/reviews?",
            Part::Checks => "GET /v1/repos/uaw/showcase/commits/",
        }));
        result
    }
}

fn data() -> Value {
    json!({"base":{"repo":{"full_name":"Uaw/Showcase"}},"head":{"repo":{"full_name":"ana/showcase"},"sha":"a".repeat(40),"ref":"add/notes"},
        "title":"Add notes","state":"open","draft":true,"number":42,"html_url":"file:///unsafe"})
}

#[test]
fn browser_urls_are_canonical_and_confined_to_pull_requests() {
    let target = Target::parse("https://github.com/Uaw/Showcase/pull/42/").unwrap();
    assert_eq!(target.url(), URL);
    for invalid in [
        "https://github.com@other.test/uaw/showcase/pull/42",
        "https://github.com/uaw/../pull/42",
        "https://github.com/uaw/showcase/pull/42?url=evil.test",
        "https://github.com/uaw/showcase/pull/42#fragment",
        "https://github.com/uaw/showcase/pull/0",
        "https://github.com/uaw/showcase/pull/+42",
        "https://github.com/uaw/showcase%2f..%2f/pull/42",
        "http://github.com/uaw/showcase/pull/42",
        "file:///tmp/pull/42",
    ] {
        assert!(Target::parse(invalid).is_err());
    }
}

#[tokio::test]
async fn verifies_login_without_exposing_keys_or_following_redirects() {
    for (status, body, expected) in [
        (200, json!({"login":"ana"}), "ana"),
        (
            200,
            json!({"login":"ana","nested":{"title":TOKEN}}),
            "Unexpected",
        ),
        (307, json!({"login":"ana"}), "Unexpected"),
        (401, json!({}), "Unauthorized"),
        (403, json!({}), "Unauthorized"),
        (429, json!({}), "rate limit"),
    ] {
        let (origin, server) = fixture(status, &body.to_string());
        let result = Api::new(origin, TOKEN.into()).unwrap().login().await;
        assert!(result.unwrap_or_else(|error| error).contains(expected));
        assert!(server.join().unwrap().starts_with("GET /v1/user"));
    }
}

#[tokio::test]
async fn matches_base_head_owner_repository_and_exact_branch_and_never_guesses() {
    let test = Test::setup();
    let mut others = vec![];
    for path in [
        "/head/ref",
        "/head/repo/full_name",
        "/head/repo/full_name",
        "/base/repo/full_name",
    ] {
        let mut other = data();
        *other.pointer_mut(path).unwrap() = json!(match others.len() {
            0 => "ADD/notes",
            1 => "ana/other",
            2 => "someone/showcase",
            _ => "ana/showcase",
        });
        others.push(other);
    }
    for (values, expected) in [
        (json!(others), "No matching"),
        (json!([data(), data()]), "Multiple possible"),
    ] {
        let error = test
            .request(Part::Pull, None, 200, values)
            .await
            .unwrap_err();
        assert!(error.contains(expected));
        assert!(linked(&db(&test.engine).unwrap(), CHAT).unwrap().is_none());
    }
    others.push(data());
    let draft = test
        .request(Part::Pull, None, 200, json!(others))
        .await
        .unwrap();
    assert_eq!(draft.state, "draft");
    assert_eq!(draft.target.url(), URL);
    // The remote no longer exists. Refresh must use the saved identity.
    git(&test.dir, &["remote", "remove", "origin"]);
    let mut item = data();
    item["draft"] = json!(false);
    item["head"]["repo"] = Value::Null;
    for state in ["open", "closed", "merged"] {
        if state == "merged" {
            item["merged_at"] = json!("2026-12-11T00:00:00Z");
        } else {
            item["state"] = json!(state);
        }
        let result = test
            .request(Part::Pull, None, 200, item.clone())
            .await
            .unwrap();
        assert_eq!(result.state, state);
    }
    for (status, expected) in [(401, "Unauthorized"), (404, "Missing")] {
        assert!(test
            .request(Part::Pull, None, status, json!({}))
            .await
            .unwrap_err()
            .contains(expected));
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let offline = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    assert!(refresh(
        &test.engine,
        offline,
        CHAT.into(),
        &test.checkout,
        Part::Pull,
        None
    )
    .await
    .unwrap_err()
    .contains("Offline"));
    drop(test.engine);
    let engine = Engine::open(Profile::isolated(test.dir.path()).unwrap()).unwrap();
    let saved = status(&db(&engine).unwrap()).unwrap();
    assert_eq!(saved.pulls[CHAT].state, "merged");
    assert!(chrono::DateTime::parse_from_rfc3339(&saved.pulls[CHAT].updated).is_ok());
    assert!(!serde_json::to_string(&saved).unwrap().contains(TOKEN));
    for path in ["chat.sqlite", "chat.sqlite-wal"] {
        assert!(!std::fs::read(test.dir.path().join("v1").join(path))
            .unwrap()
            .windows(TOKEN.len())
            .any(|chunk| chunk == TOKEN.as_bytes()));
    }
    save(&engine, None).unwrap();
    assert_eq!(
        test.dir
            .path()
            .join("v1/keystore")
            .read_dir()
            .unwrap()
            .count(),
        0
    );
    assert!(status(&db(&engine).unwrap()).unwrap().pulls.is_empty());
}

#[tokio::test]
async fn manual_link_independent_details_and_invalidating_a_changed_head() {
    let test = Test::setup();
    let mut item = data();
    item["number"] = json!(41);
    assert!(test
        .request(Part::Pull, Some(URL), 200, item)
        .await
        .is_err());
    let pull = test
        .request(Part::Pull, Some(URL), 200, data())
        .await
        .unwrap();
    let checks = json!({"total_count":2,"check_runs":[{"status":"completed","conclusion":"success"},{"status":"in_progress"}]});
    let result = test.request(Part::Checks, None, 200, checks).await.unwrap();
    assert_eq!(result.checks.unwrap().label, "1 passed · 1 pending");
    assert!(result.reviews.is_none());
    let reviews = json!([
        {"user":{"id":3},"state":"CHANGES_REQUESTED","commit_id":pull.head},
        {"user":{"id":3},"state":"APPROVED","commit_id":pull.head},
        {"user":{"id":4},"state":"CHANGES_REQUESTED","commit_id":"b".repeat(40)}
    ]);
    let both = test
        .request(Part::Reviews, None, 200, reviews)
        .await
        .unwrap();
    assert_eq!(both.reviews.as_ref().unwrap().label, "1 approved");
    assert_eq!(both.checks.as_ref().unwrap().label, "1 passed · 1 pending");
    let stale = Request::prepare(&db(&test.engine).unwrap(), CHAT.into(), &test.checkout).unwrap();
    let mut changed = data();
    changed["head"]["sha"] = json!("c".repeat(40));
    let new = test.request(Part::Pull, None, 200, changed).await.unwrap();
    assert!(new.reviews.is_none() && new.checks.is_none());
    let mut db = db(&test.engine).unwrap();
    assert!(stale.commit(&mut db, both, Part::Checks).is_err());
    db.execute(
        "UPDATE conversations SET checkout_id=NULL WHERE id=?1",
        [CHAT],
    )
    .unwrap();
    assert!(linked(&db, CHAT).unwrap().is_none());
    assert!(cached(&db, &new.target).unwrap().is_none());
}
