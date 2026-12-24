use super::*;
use serde_json::json;

fn basic(engine: &Engine, endpoint: &str) -> Plan {
    let a=engine.save_account(serde_json::from_value(json!({"provider":"ollama","name":"Local","endpoint":endpoint,"manualModels":["qwen3"]})).unwrap()).unwrap();
    serde_json::from_value(json!({
        "name":"Morning briefing","prompt":"Brief me","timing":{"zone":"UTC","date":"2026-01-01","time":"09:00","weekdays":[],"skipMissed":false},
        "notification":{"enabled":false},"append":false,"accountId":a.id,"revision":a.revision,"model":"qwen3",
        "tools":{"mcp":false,"delegate":false,"limits":{"seconds":45,"requests":4,"concurrency":2,"depth":1,"children":2}},
        "mode":"readOnly","sources":[],"rules":[]
    })).unwrap()
}

pub(super) fn seed(engine: &Engine, endpoint: &str) -> String {
    let plan = basic(engine, endpoint);
    let review = engine.inspect_automation(&plan).unwrap();
    let id = save(engine, None, None, plan, review, false).unwrap();
    engine
        .connection()
        .unwrap()
        .execute("UPDATE schedules SET next=unixepoch() WHERE id=?1", [&id])
        .unwrap();
    id
}

fn root() -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let e = Engine::open(Profile::isolated(dir.path()).unwrap()).unwrap();
    (dir, e)
}
fn run(e: &Engine) {
    let worker = Engine::worker(e.profile().clone()).unwrap();
    worker::drain(&worker).unwrap()
}
fn overview(e: &Engine) -> serde_json::Value {
    serde_json::to_value(queue::list(&e.connection().unwrap()).unwrap()).unwrap()
}
fn save_new(e: &Engine, p: Plan) -> String {
    let review = e.inspect_automation(&p).unwrap();
    e.create_automation(p, review, false).unwrap()
}

#[test]
fn missing_credential_removed_model_and_replaced_destination_fail_visibly() {
    for change in [
        "key_ref='missing'",
        "manual_models='[]'",
        "endpoint='https://other.invalid/v1'",
    ] {
        let (_root, e) = root();
        seed(&e, "http://127.0.0.1:1/v1");
        e.connection()
            .unwrap()
            .execute(&format!("UPDATE accounts SET {change}"), [])
            .unwrap();
        run(&e);
        let history = overview(&e);
        assert_eq!(history[0]["status"], "failed");
        let error = history[0]["error"].as_str().unwrap();
        assert!(
            error.contains("key") || error.contains("model") || error.contains("destination"),
            "{error}"
        );
        assert!(!error.contains("other.invalid"));
    }
}

#[test]
fn unavailable_keystore_prevents_provider_dispatch() {
    let (_dir, e) = root();
    let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    seed(&e, &format!("http://{}/v1", socket.local_addr().unwrap()));
    e.connection()
        .unwrap()
        .execute("UPDATE accounts SET key_ref='locked'", [])
        .unwrap();
    // Simulate a backend access error, distinct from an absent key. Never
    // lock or query the developer's real keychain.
    let blocked = e
        .profile()
        .database()
        .with_file_name("keystore")
        .join("locked");
    std::fs::create_dir_all(blocked).unwrap();
    run(&e);
    let history = overview(&e);
    assert_eq!(history[0]["status"], "failed");
    assert!(history[0]["error"].as_str().unwrap().contains("keychain"));
    assert_eq!(
        socket.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn paused_deadlines_do_not_run_on_resume_but_a_sleep_is_accounted_for() {
    let (_dir, e) = root();
    let id = seed(&e, "http://127.0.0.1:1/v1");
    queue::change(&e, &id, "pause").unwrap();
    queue::change(&e, &id, "resume").unwrap();
    run(&e);
    assert_eq!(overview(&e), json!([]));
    let mut p = basic(&e, "http://127.0.0.1:2/v1");
    p.timing.skip_missed = true;
    let id = save_new(&e, p);
    e.connection()
        .unwrap()
        .execute(
            "UPDATE schedules SET next=unixepoch()-7200 WHERE id=?1",
            [id],
        )
        .unwrap();
    run(&e);
    run(&e);
    let history = overview(&e);
    assert_eq!(history.as_array().unwrap().len(), 1);
    assert_eq!(history[0]["status"], "skipped");
    assert_eq!(history[0]["missed"], 1);
    assert!(history[0]["chatId"].is_null());
}

#[test]
fn offline_server_retry_and_run_now_have_independent_claims() {
    let (_root, e) = root();
    let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let id = seed(&e, &format!("http://{}/v1", socket.local_addr().unwrap()));
    drop(socket);
    run(&e);
    let first = overview(&e);
    assert_eq!(first[0]["status"], "failed");
    let run_id = first[0]["id"].as_str().unwrap();
    queue::change(&e, run_id, "retry").unwrap();
    assert!(queue::change(&e, run_id, "retry").is_err());
    run(&e);
    queue::change(&e, &id, "run").unwrap();
    run(&e);
    run(&e);
    let rows = overview(&e);
    assert_eq!(rows.as_array().unwrap().len(), 3);
    assert_eq!(rows[0]["kind"], "manual");
    assert_eq!(rows[1]["kind"], "retry");
    assert_eq!(rows[2]["kind"], "scheduled");
    let chat = rows[2]["chatId"].as_str().unwrap();
    e.update_chat(chat, crate::chat::ChatChange::Delete)
        .unwrap();
    assert_eq!(overview(&e), rows);
}

#[test]
fn busy_append_waits_once_and_pause_revokes_queued_work() {
    let (_root, e) = root();
    let mut p = basic(&e, "http://127.0.0.1:1/v1");
    let chat = e.create_chat(None, false, false).unwrap();
    p.chat_id = Some(chat.clone());
    p.append = true;
    p.timing.date = None;
    p.timing.weekdays = vec![1, 2, 3, 4, 5];
    let id = save_new(&e, p);
    {
        let db = e.connection().unwrap();
        db.execute("INSERT INTO runs(id,conversation_id,destination,context,status,usage,created_at) VALUES('live',?1,'{}','[]','pending','{}','today')",[&chat]).unwrap();
        db.execute("UPDATE schedules SET next=unixepoch()-864000", [])
            .unwrap();
    }
    assert!(queue::claim(&e, "owner", now()).unwrap().is_none());
    assert!(queue::claim(&e, "owner", now() + 864000).unwrap().is_none());
    let rows = overview(&e);
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["status"], "waiting");
    assert!(rows[0]["missed"].as_u64().unwrap() > 1);
    queue::change(&e, &id, "pause").unwrap();
    assert_eq!(overview(&e)[0]["status"], "stopped");
    assert!(queue::claim(&e, "owner", now() + 864000).unwrap().is_none());
    queue::change(&e, &id, "resume").unwrap();
    queue::change(&e, &id, "disable").unwrap();
    assert!(queue::change(&e, &id, "run").is_err());
    assert!(queue::change(&e, &id, "resume").is_err());
}

#[test]
fn unrestricted_consent_is_per_edit_and_never_comes_from_imported_fields() {
    let (_root, e) = root();
    let mut p = basic(&e, "http://127.0.0.1:1/v1");
    let mut raw = serde_json::to_value(&p).unwrap();
    raw["consent"] = json!(true);
    assert!(serde_json::from_value::<Plan>(raw).is_err());
    p.mode = Mode::Unrestricted;
    let review = e.inspect_automation(&p).unwrap();
    assert!(e.create_automation(p.clone(), review, false).is_err());
    let review = e.inspect_automation(&p).unwrap();
    let id = e.create_automation(p.clone(), review, true).unwrap();
    let old = e.inspect_automation(&p).unwrap();
    p.prompt = "Another task".into();
    assert!(save(&e, Some(id.clone()), Some(1), p.clone(), old, true).is_err());
    let fresh = e.inspect_automation(&p).unwrap();
    assert!(save(&e, Some(id), Some(1), p, fresh, false).is_err());
}

#[test]
fn selected_artifact_must_still_exist_and_never_grants_edit_authority() {
    use crate::chat::artifacts::Format;
    let (_root, e) = root();
    let mut p = basic(&e, "http://127.0.0.1:1/v1");
    let chat = e.create_chat(None, false, false).unwrap();
    let doc = serde_json::to_value(
        e.create_document(&chat, "Briefing", Format::Markdown, None)
            .unwrap(),
    )
    .unwrap();
    p.artifact = Some(
        serde_json::from_value(json!({"artifactId":doc["id"],"revisionId":doc["selected"]}))
            .unwrap(),
    );
    p.sources
        .push(format!("artifact/{}", doc["selected"].as_str().unwrap()));
    p.chat_id = Some(chat.clone());
    let review = serde_json::to_value(e.inspect_automation(&p).unwrap()).unwrap();
    assert_eq!(review["history"][0]["kind"], "delegatedArtifact");
    save_new(&e, p);
    e.save_document(
        &chat,
        doc["id"].as_str().unwrap(),
        doc["selected"].as_str().unwrap(),
        "New version",
        0,
    )
    .unwrap();
    run(&e);
    assert_eq!(overview(&e)[0]["error"], STALE);
    assert!(overview(&e)[0]["chatId"].is_null());
}

fn ask(e: &Engine, mode: Mode, limit: u32) -> (String, String) {
    let call = json!({"choices":[{"delta":{"tool_calls":[{"index":0,"type":"function","id":"call_1","function":{"name":"web_search","arguments":"{\"query\":\"Park hours\"}"}}]},"finish_reason":"tool_calls"}]});
    let (endpoint, request) =
        crate::providers::fixture(200, &format!("data: {call}\n\ndata: [DONE]\n\n"));
    let mut p = basic(e, &endpoint);
    let search=e.save_integration(serde_json::from_value(json!({"name":"Park","kind":"search","server":{"endpoint":"http://127.0.0.1:1/search"}})).unwrap()).unwrap();
    let mut raw = serde_json::to_value(&p).unwrap();
    raw["tools"]["searchId"] = serde_json::to_value(search).unwrap()["id"].clone();
    raw["tools"]["limits"]["requests"] = json!(limit);
    p = serde_json::from_value(raw).unwrap();
    p.mode = mode;
    if mode == Mode::Preapproved {
        p.rules.push(Rule {
            tool: "web_search".into(),
            arguments_text: r#"{"query":"Other park"}"#.into(),
        });
    }
    let id = save_new(e, p);
    run(e);
    let rows = overview(e);
    assert_eq!(rows[0]["status"], "approval", "{rows}");
    assert!(request.join().unwrap().contains("Brief me"));
    let action = &rows[0]["actions"][0];
    assert_eq!(action["arguments"]["query"], "Park hours");
    (id, action["id"].as_str().unwrap().into())
}

#[test]
fn approval_survives_multiple_wakes_and_denial_does_not_reset_budget() {
    let (_root, e) = root();
    let (_, action) = ask(&e, Mode::Ask, 1);
    let profile = e.profile().clone();
    drop(e);
    let desktop = Engine::open(profile).unwrap();
    run(&desktop);
    assert_eq!(overview(&desktop)[0]["status"], "approval");
    assert!(desktop.decide_tool(&action, false).unwrap());
    assert!(desktop.decide_tool(&action, true).is_err());
    run(&desktop);
    let rows = overview(&desktop);
    assert_eq!(rows[0]["actions"][0]["status"], "denied");
    assert!(
        rows[0]["error"]
            .as_str()
            .unwrap()
            .contains("request or spending limit"),
        "{rows}"
    );
}

#[test]
fn exception_needs_a_decision_and_an_edited_endpoint_cannot_use_it() {
    let (_root, e) = root();
    let (_, action) = ask(&e, Mode::Preapproved, 3);
    assert!(e.decide_tool(&action, true).unwrap());
    e.connection()
        .unwrap()
        .execute("UPDATE accounts SET revision=revision+1", [])
        .unwrap();
    run(&e);
    let rows = overview(&e);
    assert_eq!(rows[0]["status"], "failed");
    assert_eq!(rows[0]["actions"][0]["status"], "expired");
}

#[test]
fn disabling_a_paused_approval_expires_even_a_late_decision() {
    let (_root, e) = root();
    let (id, action) = ask(&e, Mode::Ask, 2);
    queue::change(&e, &id, "disable").unwrap();
    assert!(e.decide_tool(&action, true).is_err());
    run(&e);
    assert_eq!(overview(&e)[0]["status"], "stopped");
}

#[test]
fn an_approval_never_stores_another_calls_integration_key() {
    let (_dir, e) = root();
    let calls = ["Maps", "synthetic-value-98"]
        .into_iter()
        .enumerate()
        .map(|(i, query)| {
            json!({
                "index":i, "id":format!("call_{i}"), "type":"function",
                "function":{"name":"web_search", "arguments":json!({"query":query}).to_string()}
            })
        })
        .collect::<Vec<_>>();
    let response = json!({"choices":[{"delta":{"tool_calls":calls},"finish_reason":"tool_calls"}]});
    let (endpoint, request) =
        crate::providers::fixture(200, &format!("data: {response}\n\ndata: [DONE]\n\n"));
    let mut p = basic(&e, &endpoint);
    let search = e.save_integration(serde_json::from_value(json!({
        "name":"Search","kind":"search","key":"synthetic-value-98","server":{"endpoint":"http://127.0.0.1:1/search"}
    })).unwrap()).unwrap();
    let mut raw = serde_json::to_value(&p).unwrap();
    raw["tools"]["searchId"] = serde_json::to_value(search).unwrap()["id"].clone();
    p = serde_json::from_value(raw).unwrap();
    p.mode = Mode::Ask;
    save_new(&e, p);
    run(&e);
    assert!(!request.join().unwrap().contains("synthetic-value-98"));
    let rows = overview(&e);
    assert_eq!(rows[0]["status"], "failed", "{rows}");
    assert_eq!(rows[0]["actions"], json!([]));
    assert!(rows[0]["error"].as_str().unwrap().contains("credential"));
    assert!(!rows.to_string().contains("synthetic-value-98"));
}

#[test]
fn skip_missed_also_expires_a_one_time_job_queued_behind_a_busy_chat() {
    let (_dir, e) = root();
    let mut p = basic(&e, "http://127.0.0.1:1/v1");
    let chat = e.create_chat(None, false, false).unwrap();
    p.chat_id = Some(chat.clone());
    p.append = true;
    p.timing.skip_missed = true;
    save_new(&e, p);
    let clock = now();
    {
        let db = e.connection().unwrap();
        db.execute(
            "INSERT INTO runs(id,conversation_id,destination,context,status,usage,created_at)
        VALUES('live',?1,'{}','[]','pending','{}','today')",
            [&chat],
        )
        .unwrap();
        db.execute("UPDATE schedules SET next=?1", [clock]).unwrap();
    }
    assert!(queue::claim(&e, "owner", clock).unwrap().is_none());
    assert_eq!(overview(&e)[0]["status"], "waiting");
    e.connection()
        .unwrap()
        .execute("UPDATE runs SET status='completed'", [])
        .unwrap();
    assert!(queue::claim(&e, "owner", clock + 3600).unwrap().is_none());
    assert_eq!(overview(&e)[0]["status"], "skipped");
}
