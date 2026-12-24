use super::*;
use crate::{
    checkouts::{self, Checkout},
    providers::Call,
};
use serde_json::{to_value, Value};
use std::{fs, path::Path, process::Command};
use tokio::time::{sleep, timeout};

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap()
}
struct Case {
    dir: TempDir,
    e: Engine,
    account: Account,
    chat: String,
    c: Checkout,
    project: String,
}
impl Case {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("demo");
        fs::create_dir(&root).unwrap();
        git(&root, &["init", "-b", "main"]);
        git(&root, &["config", "user.name", "Example"]);
        git(&root, &["config", "user.email", "nobody@example.test"]);
        fs::write(root.join("route"), "Blue line\n").unwrap();
        git(&root, &["add", "route"]);
        git(&root, &["commit", "-m", "Initial"]);
        let e = launch(&dir);
        let account = add(&e, "Home");
        let project = e.save_project(None, "Home", "").unwrap();
        let chat = e.create_chat(Some(&project), false, false).unwrap();
        let c = checkouts::attach(&e, &chat, root.to_str().unwrap()).unwrap();
        Self {
            dir,
            e,
            account,
            chat,
            c,
            project,
        }
    }
    fn root(&self) -> &Path {
        Path::new(&self.c.path)
    }
    fn file(&self) -> String {
        fs::read_to_string(self.root().join("route")).unwrap()
    }
    fn request(&self, mode: &str) -> SendInput {
        let mut req = input(
            &self.account,
            Some(&self.e.load_chat(&self.chat).unwrap()),
            "Review the route",
        );
        req.tools = Some(
            serde_json::from_value(
                json!({"mcp":false,"delegate":true,"coding":{"mode":mode,"checkout":self.c.id},
            "limits":{"seconds":90,"requests":12,"children":3,"depth":2,"concurrency":1}}),
            )
            .unwrap(),
        );
        req
    }
    async fn pending(&self) -> Value {
        loop {
            if let Ok(s)=self.e.connection().unwrap().query_row(
                "SELECT proposal FROM actions WHERE status='approval' AND decision IS NULL ORDER BY rowid LIMIT 1",[],|r|r.get::<_,String>(0)){
                return serde_json::from_str(&s).unwrap()
            }
            sleep(Duration::from_millis(10)).await;
        }
    }
    async fn decide(&self, approve: bool) -> Value {
        let p = self.pending().await;
        self.e
            .decide_tool(p["id"].as_str().unwrap(), approve)
            .unwrap();
        p
    }
    async fn run(
        &self,
        mode: &str,
        calls: Vec<Call>,
        control: impl std::future::Future<Output = ()>,
    ) -> Chat {
        let req = self.request(mode);
        let review = self.e.prepare_chat(&req).unwrap();
        let script = Script(calls);
        timeout(Duration::from_secs(60), async {
            let (result, ()) = tokio::join!(
                self.e.execute(req, review, vec![], |_| {}, &script),
                control
            );
            result.unwrap()
        })
        .await
        .unwrap()
    }
}
struct Script(Vec<Call>);
impl Transport for Script {
    async fn stream(
        &self,
        req: Request<'_>,
        mut emit: impl FnMut(Delta) -> Result<(), String> + Send,
    ) -> Result<(), String> {
        if req.messages.last().unwrap().content == "Inspect the route" {
            assert_eq!(
                req.tools
                    .definitions
                    .iter()
                    .map(|t| &t.name)
                    .collect::<Vec<_>>(),
                ["read_file"]
            );
            if req.tools.rounds.is_empty() {
                return emit(Delta::Call(call("read_file", json!({"path":"route"}))));
            }
        } else if let Some(c) = self.0.get(req.tools.rounds.len()) {
            return emit(Delta::Call(c.clone()));
        }
        emit(Delta::Text("Reviewed".into()))
    }
}
fn call(name: &str, arguments: Value) -> Call {
    Call {
        name: name.into(),
        arguments,
    }
}
fn patch() -> Call {
    call(
        "patch_file",
        json!({"path":"route","before":"Blue","after":"Green"}),
    )
}

#[tokio::test]
async fn approved_patch_inspection_child_and_commit_preserve_unrelated_staging_and_history() {
    let t = Case::new();
    let other = t.root().join("keep");
    fs::write(&other, "staged").unwrap();
    git(t.root(), &["add", "keep"]);
    fs::write(&other, "private revision").unwrap();
    let calls = vec![
        patch(),
        call("git_diff", json!({})),
        call(
            "delegate",
            json!({"checkout":"current","goal":"Inspect the route","tools":["read_file"],"seconds":30,"requests":2}),
        ),
        call(
            "git_commit",
            json!({"paths":["route"],"message":"Update route"}),
        ),
    ];
    let chat = t
        .run("edit", calls, async {
            let p = t.decide(true).await;
            assert_eq!(
                p["arguments"]["review"]["changes"][0]["after"]["text"],
                "Green line\n"
            );
            let diff = t.decide(true).await;
            assert!(diff["arguments"]["review"]["preview"]
                .as_str()
                .unwrap()
                .contains("+Green line"));
            assert_eq!(t.decide(true).await["arguments"]["checkout"], t.c.path);
            assert_eq!(
                t.decide(true).await["arguments"]["review"]["preview"],
                "Green line\n"
            );
            let commit = t.decide(true).await;
            assert_eq!(commit["arguments"]["review"]["author"], "Example");
            assert!(!commit.to_string().contains("private revision"));
        })
        .await;
    let turn = &chat.turns[0];
    assert_eq!(turn.status, "completed", "{:?}", turn.error);
    assert_eq!(to_value(turn).unwrap()["budget"]["requests"], 7);
    assert_eq!(git(t.root(), &["show", "HEAD:route"]), "Green line\n");
    assert_eq!(git(t.root(), &["show", ":keep"]), "staged");
    assert_eq!(
        git(t.root(), &["diff", "--cached", "--name-only"]),
        "keep\n"
    );
    assert_eq!(
        git(t.root(), &["ls-tree", "--name-only", "HEAD"]),
        "route\n"
    );
    assert_eq!(fs::read_to_string(other).unwrap(), "private revision");
    let fork =
        t.e.branch_chat(&t.chat, Some(&format!("{}/assistant", turn.run_id)))
            .unwrap();
    drop(t.e);
    let reopened = launch(&t.dir);
    assert_eq!(reopened.load_chat(&fork).unwrap().turns[0].calls.len(), 4);
    assert_eq!(
        git(Path::new(&t.c.path), &["rev-list", "--count", "HEAD"]),
        "2\n"
    );
}

#[tokio::test]
async fn commit_does_not_replace_a_concurrent_index_lock_or_publish_a_ref() {
    let t = Case::new();
    fs::write(t.root().join("route"), "Changed route").unwrap();
    let lock = Path::new(&t.c.git_dir).join("index.lock");
    let index = Path::new(&t.c.git_dir).join("index");
    let original = fs::read(&index).unwrap();
    let head = git(t.root(), &["rev-parse", "HEAD"]);
    t.run(
        "edit",
        vec![call(
            "git_commit",
            json!({"paths":["route"],"message":"Update"}),
        )],
        async {
            t.pending().await;
            fs::write(&lock, b"concurrent git").unwrap();
            t.decide(true).await;
        },
    )
    .await;
    assert_eq!(git(t.root(), &["rev-parse", "HEAD"]), head);
    assert_eq!(fs::read(index).unwrap(), original);
    assert_eq!(fs::read(lock).unwrap(), b"concurrent git");
    assert_eq!(t.file(), "Changed route");
}

#[tokio::test]
async fn outside_permissions_stale_and_revoked_approvals_never_write() {
    let t = Case::new();
    t.run("inspect", vec![patch()], async {
        assert_eq!(t.decide(false).await["canApprove"], false)
    })
    .await;
    t.run("edit", vec![patch()], async {
        assert_eq!(t.decide(false).await["canApprove"], true)
    })
    .await;
    assert_eq!(t.file(), "Blue line\n");
    let chat = t
        .run("edit", vec![patch()], async {
            let p = t.pending().await;
            fs::write(t.root().join("external"), "edited").unwrap();
            t.e.decide_tool(p["id"].as_str().unwrap(), true).unwrap();
        })
        .await;
    assert_eq!(chat.turns.last().unwrap().status, "failed");
    assert_eq!(t.file(), "Blue line\n");
    let chat = t
        .run("edit", vec![patch()], async {
            let p = t.pending().await;
            t.e.connection()
                .unwrap()
                .execute(
                    "UPDATE projects SET coding='inspect' WHERE id=?1",
                    [&t.project],
                )
                .unwrap();
            assert!(t.e.decide_tool(p["id"].as_str().unwrap(), true).is_err())
        })
        .await;
    assert_eq!(chat.turns.last().unwrap().status, "failed");
    assert!(t.e.prepare_chat(&t.request("edit")).is_err());
    assert_eq!(t.file(), "Blue line\n");
}

#[tokio::test]
async fn canceled_writer_releases_its_place_without_dispatch() {
    let t = Case::new();
    let lease = checkouts::acquire(t.e.profile(), &t.c, || false, || {}).unwrap();
    let chat = t
        .run("edit", vec![patch()], async {
            t.decide(true).await;
            loop {
                let row = t.e.load_chat(&t.chat).unwrap();
                if row.turns[0].activity.as_deref() == Some("writer") {
                    t.e.stop_chat(&row.turns[0].run_id).unwrap();
                    break;
                }
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
    drop(lease);
    assert_eq!(chat.turns[0].status, "stopped");
    assert_eq!(t.file(), "Blue line\n");
    assert!(checkouts::acquire(t.e.profile(), &t.c, || false, || {}).is_ok());
}

#[cfg(unix)]
#[tokio::test]
async fn new_files_links_metadata_and_staged_inputs_fail_closed() {
    let t = Case::new();
    let outside = t.dir.path().join("outside");
    fs::write(&outside, "external").unwrap();
    std::os::unix::fs::symlink(&outside, t.root().join("link")).unwrap();
    std::os::unix::fs::symlink(t.dir.path(), t.root().join("alias")).unwrap();
    fs::hard_link(&outside, t.root().join("hard-link")).unwrap();
    let mut paths = vec![
        "../outside",
        "link",
        "alias/new",
        "hard-link",
        ".git/config",
        "/tmp/test",
        "x:stream",
    ];
    let mut calls: Vec<_> = paths
        .drain(..)
        .map(|path| {
            call(
                "patch_file",
                json!({"path":path,"before":"","after":"oops"}),
            )
        })
        .collect();
    calls.push(call(
        "patch_file",
        json!({"path":"guide","before":"","after":"New file"}),
    ));
    t.run("edit", calls, async {
        for _ in 0..7 {
            assert_eq!(t.decide(false).await["canApprove"], false);
        }
        assert_eq!(t.decide(true).await["canApprove"], true);
    })
    .await;
    assert!(!t.dir.path().join("new").exists());
    assert_eq!(fs::read_to_string(&outside).unwrap(), "external");
    assert_eq!(
        fs::read_to_string(t.root().join("guide")).unwrap(),
        "New file"
    );
    git(t.root(), &["add", "guide"]);
    t.run(
        "edit",
        vec![call(
            "git_commit",
            json!({"paths":["guide"],"message":"no"}),
        )],
        async {
            assert_eq!(t.decide(false).await["canApprove"], false);
        },
    )
    .await;
    assert_eq!(git(t.root(), &["show", ":guide"]), "New file");
}

#[cfg(unix)]
#[tokio::test]
async fn literal_argv_without_provider_credentials_runs_only_once() {
    let t = Case::new();
    let command = call(
        "run_tests",
        json!({"program":"/bin/sh","args":["-c",r#"test -z "$OPENAI_API_KEY$HOME" && printf '%s' "$1" >> count"#,"test","$(touch injected)"]}),
    );
    let chat = t
        .run("execute", vec![command.clone(), command], async {
            t.decide(false).await;
            t.pending().await;
            assert!(!t.root().join("count").exists());
            t.decide(true).await;
        })
        .await;
    assert_eq!(
        chat.turns[0].status, "completed",
        "{:?}",
        chat.turns[0].error
    );
    drop(t.e);
    let _ = launch(&t.dir).load_chat(&t.chat).unwrap();
    let root = Path::new(&t.c.path);
    assert_eq!(
        fs::read_to_string(root.join("count")).unwrap(),
        "$(touch injected)"
    );
    assert!(!root.join("injected").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn ignored_script_replaced_during_queue_requires_fresh_review() {
    let t = Case::new();
    let root = t.root();
    fs::write(root.join(".gitignore"), "verify.sh\n").unwrap();
    let script = root.join("verify.sh");
    fs::write(&script, "echo allowed > ran").unwrap();
    let lease = checkouts::acquire(t.e.profile(), &t.c, || false, || {}).unwrap();
    let before = checkouts::snapshot(&t.c).unwrap();
    let chat = t
        .run(
            "execute",
            vec![call(
                "run_tests",
                json!({"program":"/bin/sh","args":["verify.sh"]}),
            )],
            async {
                t.decide(true).await;
                while t.e.load_chat(&t.chat).unwrap().turns[0].activity.as_deref() != Some("writer")
                {
                    sleep(Duration::from_millis(10)).await;
                }
                fs::write(&script, "echo changed > ran").unwrap();
                assert_eq!(before, checkouts::snapshot(&t.c).unwrap());
                drop(lease);
            },
        )
        .await;
    let turn = &chat.turns[0];
    assert_eq!(turn.status, "failed");
    assert!(turn.error.as_ref().unwrap().contains("changed"));
    assert!(!root.join("ran").exists());
}

#[tokio::test]
async fn alternate_is_explicit_and_delegation_cannot_pass_an_installed_login_or_another_checkout() {
    let t = Case::new();
    let path = t.dir.path().join("second");
    git(
        t.root(),
        &["worktree", "add", "-b", "second", path.to_str().unwrap()],
    );
    let sibling = t.e.create_chat(Some(&t.project), false, false).unwrap();
    let alternate = checkouts::attach(&t.e, &sibling, path.to_str().unwrap()).unwrap();
    let mut input = t.request("edit");
    let mut options = to_value(input.tools.as_ref().unwrap()).unwrap();
    options["coding"]["alternate"] = json!(alternate.id);
    options["coding"]["agent"] = json!("custom");
    input.tools = Some(serde_json::from_value(options.clone()).unwrap());
    let review = t.e.prepare_chat(&input).unwrap();
    let actions = Script(vec![call(
        "delegate",
        json!({"goal":"Independent check","tools":["delegate","read_file"],"checkout":"alternate","requests":3,"seconds":30}),
    )]);
    let control = async {
        let p = t.pending().await;
        let arguments = &p["arguments"];
        assert_eq!(arguments["checkout"], alternate.path);
        assert!(!arguments["destinations"].to_string().contains(&t.c.path));
        let properties = &arguments["definitions"][1]["schema"]["properties"];
        assert_eq!(properties["checkout"]["enum"], json!(["current"]));
        assert!(properties.get("agent").is_none());
        t.e.decide_tool(p["id"].as_str().unwrap(), false).unwrap();
    };
    let (result, ()) = tokio::join!(
        t.e.execute(input, review, vec![], |_| {}, &actions),
        control
    );
    assert_eq!(result.unwrap().turns[0].status, "completed");
    let mut req = t.request("inspect");
    let temporary = t.e.create_chat(Some(&t.project), true, false).unwrap();
    req.chat_id = Some(temporary);
    req.head = None;
    assert!(t.e.prepare_chat(&req).is_err());
    let mut req = t.request("edit");
    options["limits"]["spendUsd"] = json!(0.5);
    req.tools = Some(serde_json::from_value(options).unwrap());
    assert!(t
        .e
        .prepare_chat(&req)
        .err()
        .unwrap()
        .contains("spending limit"));
}

#[cfg(unix)]
#[tokio::test]
async fn revocation_stops_an_active_command_and_preserves_completed_work() {
    let t = Case::new();
    let marker = t.root().join("started");
    let process = call(
        "run_command",
        json!({"program":"/bin/sh","args":["-c","echo started > started && exec sleep 45"]}),
    );
    let chat = t
        .run("execute", vec![process], async {
            t.decide(true).await;
            while !marker.exists() {
                sleep(Duration::from_millis(10)).await;
            }
            t.e.connection()
                .unwrap()
                .execute("UPDATE projects SET coding='off' WHERE id=?1", [&t.project])
                .unwrap();
        })
        .await;
    assert_eq!(chat.turns[0].status, "stopped");
    assert!(marker.exists());
    assert!(checkouts::acquire(t.e.profile(), &t.c, || false, || {}).is_ok());
}
