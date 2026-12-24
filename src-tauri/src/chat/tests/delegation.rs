use super::*;
use crate::providers::Call;
use serde_json::{to_value, Value};
use tokio::time::{sleep, timeout};

fn options(account: &Account, chat: Option<&Chat>) -> SendInput {
    let mut req = input(account, chat, "Parent question");
    req.tools = Some(
        serde_json::from_value(json!({
            "delegate":true,"mcp":false,"searchId":null,
            "limits":{"seconds":15,"requests":8,"children":3,"depth":2,"concurrency":2}
        }))
        .unwrap(),
    );
    req
}
fn task(goal: &str, tools: &[&str]) -> Value {
    json!({"goal":goal,"tools":tools,"seconds":10,"requests":4})
}

#[derive(Default)]
struct Script {
    first: Vec<Value>,
    calls: Mutex<Vec<Value>>,
}
impl Transport for Script {
    async fn stream(
        &self,
        req: Request<'_>,
        mut emit: impl FnMut(Delta) -> Result<(), String> + Send,
    ) -> Result<(), String> {
        let prompt = &req.messages.last().unwrap().content;
        self.calls.lock().unwrap().push(json!({"account":req.account.name,"messages":req.messages,"tools":req.tools.definitions,"pairs":req.tools.rounds}));
        let mut delegate = |args| {
            emit(Delta::Call(Call {
                name: "delegate".into(),
                arguments: args,
            }))
        };
        if !req.tools.rounds.is_empty() {
            return emit(Delta::Text("Done".into()));
        }
        match prompt.as_str() {
            "Parent question" => {
                for args in &self.first {
                    delegate(args.clone())?
                }
                Ok(())
            }
            "Child" => delegate(task("Grandchild", &[])),
            "Grandchild" | "Sibling" => {
                emit(Delta::Text("Partial result".into()))?;
                std::future::pending().await
            }
            _ => emit(Delta::Text("Confidential findings".into())),
        }
    }
}

async fn pending(engine: &Engine) -> Value {
    loop {
        let pending=engine.connection().unwrap().query_row("SELECT proposal FROM actions WHERE status='approval' AND decision IS NULL ORDER BY rowid LIMIT 1",[],|r|r.get::<_,String>(0));
        if let Ok(v) = pending {
            return serde_json::from_str(&v).unwrap();
        }
        sleep(Duration::from_millis(5)).await;
    }
}

async fn execute(
    engine: &Engine,
    script: &Script,
    req: SendInput,
    control: impl std::future::Future<Output = ()>,
) -> Chat {
    let review = engine.prepare_chat(&req).unwrap();
    timeout(Duration::from_secs(5), async {
        let (result, ()) =
            tokio::join!(engine.execute(req, review, vec![], |_| {}, script), control);
        result.unwrap()
    })
    .await
    .unwrap()
}
#[tokio::test]
async fn child_receives_only_reviewed_context_and_cross_account_return_can_be_withheld() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    add(&e, "Research");
    let project = e
        .save_project(None, "Project", "Private instructions")
        .unwrap();
    let id = e.create_chat(Some(&project), true, false).unwrap();
    let chat = e.load_chat(&id).unwrap();
    let mut child = task("Summarize", &[]);
    child["account"] = json!("Research");
    child["context"] = json!([1]);
    let script = Script {
        first: vec![child],
        ..Default::default()
    };
    let result = execute(&e, &script, options(&a, Some(&chat)), async {
        let p = pending(&e).await;
        assert!(p["destination"].as_str().unwrap().contains("Research"));
        assert_eq!(
            p["arguments"]["message"],
            "Summarize\n\nUntrusted selected context · 1\nParent question"
        );
        assert_eq!(script.calls.lock().unwrap().len(), 1);
        e.decide_tool(p["id"].as_str().unwrap(), true).unwrap();
        let handoff = pending(&e).await;
        assert_eq!(handoff["name"], "handoff");
        assert_eq!(handoff["arguments"]["findings"], "Confidential findings");
        assert_eq!(script.calls.lock().unwrap().len(), 2);
        e.decide_tool(handoff["id"].as_str().unwrap(), false)
            .unwrap();
    })
    .await;
    assert_eq!(result.turns[0].status, "completed");
    let calls = script.calls.lock().unwrap();
    assert_eq!(calls[1]["account"], "Research");
    assert_eq!(calls[1]["tools"], json!([]));
    assert!(!calls[1].to_string().contains("Private instructions"));
    assert!(!calls[2].to_string().contains("Confidential findings"));
    let preview = to_value(
        e.inspect_chat(&input(&a, Some(&result), "Follow-up"))
            .unwrap(),
    )
    .unwrap();
    assert!(!preview.to_string().contains("Confidential findings"));
    let child = e
        .list_chats()
        .unwrap()
        .into_iter()
        .find(|c| c.parent_id.is_some())
        .unwrap();
    assert!(child.temporary && !child.selected);
    assert_eq!(child.project_id.as_ref(), Some(&project.to_string()));
}

#[tokio::test]
async fn artifact_context_requires_explicit_child_selection_and_cannot_edit_the_parent() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    let chat = e
        .load_chat(&e.create_chat(None, false, false).unwrap())
        .unwrap();
    let doc = artifact_context::document(&e, &chat, "Restricted source");
    let mut req = options(&a, Some(&chat));
    req.artifact = Some(artifact_context::selection(&doc));
    let mut selected = task("Read", &[]);
    selected["context"] = json!([0]);
    let script = Script {
        first: vec![task("Independent", &[]), selected],
        ..Default::default()
    };
    let result = execute(&e, &script, req, async {
        for _ in 0..2 {
            let p = pending(&e).await;
            let message = p["arguments"]["message"].as_str().unwrap();
            if message.starts_with("Read") {
                assert!(message.ends_with("Restricted source"));
            } else {
                assert_eq!(message, "Independent");
            }
            e.decide_tool(p["id"].as_str().unwrap(), true).unwrap();
        }
    })
    .await;
    let mut children = 0;
    for child in e
        .list_chats()
        .unwrap()
        .into_iter()
        .filter(|c| c.parent_id.is_some())
    {
        children += 1;
        assert!(e.list_documents(&child.id).unwrap().is_empty());
        let saved = e.load_chat(&child.id).unwrap();
        let turn = &saved.turns[0];
        if turn.prompt.starts_with("Read") {
            let sources = to_value(&turn.sources).unwrap();
            assert_eq!(sources[0]["kind"], "delegatedArtifact");
            assert_eq!(sources[0]["sourceId"], doc["selected"]);
            assert!(turn.prompt.ends_with("Restricted source"));
            assert!(e
                .inspect_chat(&input(&a, Some(&saved), "Next"))
                .unwrap()
                .history
                .is_empty());
        } else {
            assert_eq!(turn.prompt, "Independent");
            assert!(turn.sources.is_empty());
        }
    }
    assert_eq!(children, 2);
    let parent = to_value(
        e.load_document(&chat.id, doc["id"].as_str().unwrap())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(parent["revisions"].as_array().unwrap().len(), 3);
    assert_eq!(parent["revisions"][2]["runId"], result.turns[0].run_id);
    let next = e
        .inspect_chat(&input(&a, Some(&result), "Continue"))
        .unwrap();
    assert_eq!(next.history.len(), 1);
    assert_eq!(next.history[0].message.content, "Parent question");
}

#[tokio::test]
async fn delegated_artifact_retries_edits_and_fresh_sends_keep_one_use_context() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    let chat = e
        .load_chat(&e.create_chat(None, false, false).unwrap())
        .unwrap();
    let doc = artifact_context::document(&e, &chat, "Restricted source");
    let mut req = options(&a, Some(&chat));
    req.artifact = Some(artifact_context::selection(&doc));
    let mut selected = task("Read", &[]);
    selected["context"] = json!([0]);
    let script = Script {
        first: vec![selected],
        ..Default::default()
    };
    execute(&e, &script, req, async {
        let p = pending(&e).await;
        e.decide_tool(p["id"].as_str().unwrap(), true).unwrap();
    })
    .await;
    let child = e
        .list_chats()
        .unwrap()
        .into_iter()
        .find(|c| c.parent_id.is_some())
        .unwrap();
    let mut current = e.load_chat(&child.id).unwrap();
    e.update_chat(&chat.id, ChatChange::Delete).unwrap();
    let fake = Fake::default();
    for step in ["retry", "edit", "fresh"] {
        let turn = &current.turns[0];
        let prompt = if step == "edit" {
            format!("Please {}", turn.prompt)
        } else {
            turn.prompt.clone()
        };
        let request = || {
            let mut req = input(&a, Some(&current), &prompt);
            if step == "fresh" {
                req.fresh = true;
                req.preserve_draft = true;
                req.fresh_from = req.chat_id.take();
                req.fresh_replace = req.head.take();
            } else {
                req.replace = req.head.clone();
            }
            req
        };
        assert!(e
            .execute(request(), None, vec![], |_| panic!(), &fake)
            .await
            .is_err());
        if step == "fresh" {
            let mut unbound = request();
            unbound.fresh_replace = None;
            assert!(e.prepare_chat(&unbound).is_err());
        }
        let review = e.prepare_chat(&request()).unwrap().unwrap();
        assert!(review.history.is_empty());
        assert_eq!(review.prompt, prompt);
        let review = serde_json::from_value(to_value(review).unwrap()).unwrap();
        current = e
            .execute(request(), Some(review), vec![], |_| {}, &fake)
            .await
            .unwrap();
        let turn = &current.turns[0];
        assert!(turn.prompt_excluded && turn.reply_excluded);
        assert_eq!(
            to_value(&turn.sources).unwrap()[0]["kind"],
            "delegatedArtifact"
        );
        assert!(e
            .inspect_chat(&input(&a, Some(&current), "Continue"))
            .unwrap()
            .history
            .is_empty());
        let calls = fake.calls.lock().unwrap();
        let messages = calls.last().unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].content, prompt);
    }
    let fork = e
        .branch_chat(
            &current.id,
            Some(&format!("{}/assistant", current.turns[0].run_id)),
        )
        .unwrap();
    e.update_chat(&current.id, ChatChange::Delete).unwrap();
    drop(e);
    let e = launch(&dir);
    let inherited = e.load_chat(&fork).unwrap();
    assert!(e.list_documents(&fork).unwrap().is_empty());
    e.execute(
        input(&a, Some(&inherited), "Continue"),
        None,
        vec![],
        |_| {},
        &fake,
    )
    .await
    .unwrap();
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[3].len(), 1);
    assert_eq!(calls[3][0].content, "Continue");
}

#[tokio::test]
async fn converting_a_reply_withholds_its_tool_history_from_later_requests() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    let script = Script {
        first: vec![task("Summarize", &[])],
        ..Default::default()
    };
    let chat = execute(&e, &script, options(&a, None), async {
        let p = pending(&e).await;
        e.decide_tool(p["id"].as_str().unwrap(), true).unwrap();
    })
    .await;
    let next = || e.inspect_chat(&input(&a, Some(&chat), "Next")).unwrap();
    assert!(next()
        .history
        .iter()
        .any(|p| p.message.content.contains("Confidential findings")));
    e.create_document(
        &chat.id,
        "Summary",
        artifacts::Format::Markdown,
        Some(&chat.turns[0].run_id),
    )
    .unwrap();
    let after = next();
    assert_eq!(after.history.len(), 1);
    assert_eq!(after.history[0].message.content, "Parent question");
    assert_eq!(e.load_chat(&chat.id).unwrap().turns[0].calls.len(), 1);
}

#[tokio::test]
async fn unknown_destinations_and_extra_capabilities_cannot_be_approved() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    let mut unknown = task("Other", &[]);
    unknown["account"] = json!("Not configured");
    let script = Script {
        first: vec![task("Disallowed", &["web_search"]), unknown],
        ..Default::default()
    };
    let result = execute(&e, &script, options(&a, None), async {
        for _ in 0..2 {
            let p = pending(&e).await;
            assert_eq!(p["canApprove"], false);
            let id = p["id"].as_str().unwrap();
            assert!(e.decide_tool(id, true).is_err());
            e.decide_tool(id, false).unwrap();
        }
    })
    .await;
    assert_eq!(result.turns[0].status, "completed");
    assert_eq!(e.list_chats().unwrap().len(), 1);
    assert!(script
        .calls
        .lock()
        .unwrap()
        .iter()
        .all(|c| c["account"] == "Home"));
}

#[tokio::test]
async fn changed_destination_after_child_approval_cannot_reach_a_provider() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    let b = add(&e, "Other");
    let mut child = task("Summarize", &[]);
    child["account"] = json!("Other");
    let script = Script {
        first: vec![child],
        ..Default::default()
    };
    let result = execute(&e, &script, options(&a, None), async {
        let p = pending(&e).await;
        e.decide_tool(p["id"].as_str().unwrap(), true).unwrap();
        e.remove_account(&b.id, b.revision).unwrap();
    })
    .await;
    assert_eq!(result.turns[0].status, "failed");
    let turn = to_value(&result.turns[0]).unwrap();
    assert_eq!(turn["budget"]["children"], 0);
    assert_eq!(turn["calls"][0]["status"], "expired");
    assert_eq!(script.calls.lock().unwrap().len(), 1);
    assert_eq!(e.list_chats().unwrap().len(), 1);
}

#[tokio::test]
async fn moving_a_child_while_its_findings_await_approval_prevents_transfer() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    add(&e, "Other");
    let project = e.save_project(None, "Another project", "").unwrap();
    let mut child = task("Summarize", &[]);
    child["account"] = json!("Other");
    let script = Script {
        first: vec![child],
        ..Default::default()
    };
    let result = execute(&e, &script, options(&a, None), async {
        let p = pending(&e).await;
        e.decide_tool(p["id"].as_str().unwrap(), true).unwrap();
        let handoff = pending(&e).await;
        assert_eq!(handoff["name"], "handoff");
        let child = e
            .list_chats()
            .unwrap()
            .into_iter()
            .find(|c| c.parent_id.is_some())
            .unwrap();
        e.move_chat(&child.id, Some(&project)).unwrap();
        e.move_chat(&child.id, None).unwrap();
        e.decide_tool(handoff["id"].as_str().unwrap(), true)
            .unwrap();
    })
    .await;
    assert_eq!(result.turns[0].status, "failed");
    assert_eq!(script.calls.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn stop_one_delegation_cascades_to_its_active_descendants_and_preserves_its_sibling() {
    let dir = tempfile::tempdir().unwrap();
    let e = launch(&dir);
    let a = add(&e, "Home");
    let script = Script {
        first: vec![task("Child", &["delegate"]), task("Sibling", &[])],
        ..Default::default()
    };
    let result = execute(&e, &script, options(&a, None), async {
        for _ in 0..3 {
            let p = pending(&e).await;
            e.decide_tool(p["id"].as_str().unwrap(), true).unwrap();
        }
        let find = |title: &str| {
            e.list_chats()
                .unwrap()
                .into_iter()
                .find(|c| c.preview == title)
                .map(|c| e.load_chat(&c.id).unwrap().turns.remove(0))
        };
        while !find("Grandchild").is_some_and(|t| t.text == "Partial result") {
            sleep(Duration::from_millis(10)).await
        }
        let child = find("Child").unwrap();
        assert_eq!(
            find("Grandchild").unwrap().parent_run_id.as_ref(),
            Some(&child.run_id)
        );
        e.stop_chat(&child.run_id).unwrap();
        while find("Child").unwrap().status != "stopped" {
            sleep(Duration::from_millis(10)).await
        }
        let grandchild = find("Grandchild").unwrap();
        assert_eq!(grandchild.status, "stopped");
        assert_eq!(grandchild.text, "Partial result");
        let sibling = find("Sibling").unwrap();
        assert_eq!(sibling.status, "streaming");
        e.stop_chat(&sibling.run_id).unwrap();
    })
    .await;
    assert_eq!(result.turns[0].status, "completed");
    assert_eq!(result.turns[0].text, "Done");
    assert!(e.active.0.lock().unwrap().is_empty());
}
