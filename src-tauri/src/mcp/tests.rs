use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread::{self, JoinHandle},
};

const KEY: &str = "synthetic-fixture-credential";

fn server(endpoint: &str) -> Server {
    Server {
        endpoint: endpoint.into(),
        args: vec![],
        env: BTreeMap::new(),
        secret_env: None,
    }
}

#[test]
fn only_explicit_local_commands_or_safe_http_targets() {
    for url in [
        "https://mcp.example.org/rpc",
        "http://127.0.0.1/mcp",
        "http://[::1]:8123",
        "http://localhost/mcp",
    ] {
        server(url).validate().unwrap();
    }
    for url in [
        "http://192.168.0.1",
        "http://localhost.example.org",
        "https://host/path\u{202e}",
        "https://u:p@host",
        "https://host?key=x",
        "https://host/#frag",
        "https://host/\n",
        "file:///path",
        "./run",
        "node",
        "",
    ] {
        assert!(server(url).validate().is_err());
    }
    let mut http = server("https://host");
    http.args.push("hi".into());
    assert!(http.validate().is_err());
    let local = server(if cfg!(windows) {
        r"C:\bin\mcp.exe"
    } else {
        "/bin/mcp"
    });
    for arg in [
        "--token",
        "--api-key=foo",
        "a\u{0}b",
        "Bearer value",
        "https://user:pass@host",
    ] {
        let mut s = local.clone();
        s.args.push(arg.into());
        assert!(s.validate().is_err());
    }
    for name in [
        "",
        "1bad",
        "NO=",
        "NO\n",
        "API_KEY",
        "UAW_AUTH_TOKEN",
        "DB_PASSWORD",
    ] {
        let mut s = local.clone();
        s.env.insert(name.to_owned(), "raw".to_owned());
        assert!(s.validate().is_err());
    }
    let mut s = local;
    s.env.insert("lang".into(), "en".into());
    s.secret_env = Some("LANG".into());
    assert!(s.validate().is_err());
    s.secret_env = Some("API_KEY".into());
    s.validate().unwrap();
    assert!(s.check_key(None).is_err());
    s.check_key(Some(KEY)).unwrap();
}

#[test]
fn restricted_header_paths_and_encoding() {
    let good = json!({"properties":{"options":{"properties":{"region":{"type":"string","x-mcp-header":"zone"}}}}});
    let headers = http::headers(&good, Some(&json!({"options":{"region":"a\nb"}}))).unwrap();
    assert_eq!(headers["mcp-param-zone"], "=?base64?YQpi?=");
    assert!(http::headers(&good, Some(&json!({}))).unwrap().is_empty());
    for invalid in [
        json!({"anyOf":[good]}),
        json!({"properties":{"x":{"type":"string","x-mcp-header":"x\r\nInjected:"}}}),
        json!({"properties":{"x":{"type":"boolean","x-mcp-header":"a"},"y":{"type":"integer","x-mcp-header":"A"}}}),
        json!({"properties":{"a":{"type":"number","x-mcp-header":"x"}}}),
    ] {
        assert!(http::headers(&invalid, None).is_err());
    }
}

#[test]
fn rejects_uncorrelated_messages_unhandled_requests_and_unsafe_results() {
    for duplicate in [
        br#"{"jsonrpc":"2.0","id":2,"id":1,"result":{}}"#.as_slice(),
        br#"{"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"a","na\u006de":"b"}]}}"#,
    ] {
        assert!(reply(duplicate, 1).is_err());
    }
    for bad in [
        json!({"jsonrpc":"2.0","id":0,"result":{}}),
        json!({"jsonrpc":"2.0","id":1,"result":{},"error":{"code":1}}),
        json!({"jsonrpc":"2.0","id":1,"method":"sampling/createMessage"}),
        json!({"jsonrpc":"2.0","method":"notifications/tools/list_changed"}),
        json!({"jsonrpc":"2.0","id":1,"result":null}),
        json!([{"jsonrpc":"2.0","id":1,"result":{}}]),
    ] {
        assert!(reply(bad.to_string().as_bytes(), 1).is_err());
    }
    for bad in [
        json!({"content":[{"type":"image","data":KEY}]}),
        json!({"isError":true,"content":[{"type":"text","text":KEY}]}),
        json!({"content":[{"type":"text","text":"x".repeat(32_769)}]}),
        json!({"content":"invalid"}),
        json!({"content":[]}),
    ] {
        assert!(!render(&bad, None).unwrap_err().contains(KEY));
    }
    let schema = json!({"type":"object","required":["n"]});
    let mut result = json!({"content":[],"structuredContent":{"n":1}});
    assert_eq!(render(&result, Some(&schema)).unwrap(), r#"{"n":1}"#);
    result["structuredContent"] = json!({"x":0});
    assert!(render(&result, Some(&schema)).is_err());
    assert!(!config::redacted(format!("password: {KEY}"), None, None).contains(KEY));
    let secret = r#"value"quoted"#;
    assert_eq!(
        config::redacted(json!([secret]).to_string(), Some(secret), None),
        r#"["[redacted]"]"#
    );
}

pub(crate) fn response(status: u16, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} Test\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n{body}",
        body.len()
    )
}
pub(crate) fn rpc(id: u64, result: Value) -> String {
    json!({"jsonrpc":"2.0","id":id,"result":result}).to_string()
}
pub(crate) fn ok(id: u64, result: Value) -> String {
    response(200, "Content-Type: application/json\r\n", &rpc(id, result))
}
pub(crate) fn probe() -> String {
    ok(
        1,
        json!({"resultType":"complete","supportedVersions":[MODERN],"capabilities":{"tools":{}},"_meta":{"io.modelcontextprotocol/serverInfo":{"name":"test","version":"1"}}}),
    )
}
pub(crate) fn listing(description: &str) -> String {
    ok(
        2,
        json!({"resultType":"complete","tools":[{
            "name":"weather","description":description,
            "annotations":{"readOnlyHint":true},
            "inputSchema":{"type":"object","properties":{"city":{"type":"string","x-mcp-header":"city"}},"required":["city"]}
        }]}),
    )
}

type Requests = Vec<(String, Value)>;
pub(crate) fn fixture(responses: Vec<String>) -> (Server, JoinHandle<Requests>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = server(&format!("http://{}/mcp", listener.local_addr().unwrap()));
    let handle = thread::spawn(move || {
        let mut requests = vec![];
        for response in responses {
            let started = std::time::Instant::now();
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && started.elapsed() < Duration::from_secs(10) =>
                    {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => panic!("MCP fixture did not receive an expected request"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
            }
            let headers = headers.to_ascii_lowercase();
            let size = headers
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .map(|n| n.parse::<usize>().unwrap())
                .unwrap_or(0);
            let body = if size > 0 {
                let mut bytes = vec![0; size];
                reader.read_exact(&mut bytes).unwrap();
                serde_json::from_slice(&bytes).unwrap()
            } else {
                Value::Null
            };
            requests.push((headers, body));
            let _ = socket.write_all(response.as_bytes());
        }
        requests
    });
    (endpoint, handle)
}

#[tokio::test]
async fn modern_http_rediscovers_before_a_single_sse_call_and_redacts() {
    let stream = format!(
        ": ping\r\n\r\ndata: {}\r\n\r\ndata: {}\r\n\r\n",
        json!({"jsonrpc":"2.0","method":"notifications/progress","params":{}}),
        rpc(
            3,
            json!({"resultType":"complete","content":[{"type":"text","text":format!("Cloudy 🌧 {KEY}")}]})
        )
    );
    let (server, requests) = fixture(vec![
        probe(),
        listing("forecast"),
        probe(),
        listing("forecast"),
        response(
            200,
            "Content-Type: text/event-stream; charset=utf-8\r\n",
            &stream,
        ),
    ]);
    let (_stop, cancel) = watch::channel(false);
    let found = discover(&server, Some(KEY), cancel.clone()).await.unwrap();
    assert!(found.tools[0].read_only);
    let args = json!({"city":"York"});
    let result = call(
        &server,
        &found,
        Some(KEY),
        "weather",
        &args,
        cancel,
        (
            || Ok(()),
            |discovery, tool| {
                assert_eq!(*discovery, found);
                assert_eq!(*tool, found.tools[0]);
                Ok(())
            },
        ),
    )
    .await
    .unwrap();
    assert_eq!(result, "Cloudy 🌧 [redacted]");
    let requests = requests.join().unwrap();
    for (headers, body) in &requests {
        assert!(headers.starts_with("post /mcp http/1.1"));
        assert!(headers.contains(&format!("authorization: bearer {KEY}")));
        assert!(headers.contains("accept: application/json, text/event-stream"));
        assert!(headers.contains(&format!("mcp-protocol-version: {MODERN}")));
        assert!(headers.contains(&format!("mcp-method: {}", body["method"].as_str().unwrap())));
        assert_eq!(
            body["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"],
            MODERN
        );
        assert!(!body.to_string().contains(KEY));
    }
    let (headers, body) = &requests[4];
    assert!(headers.contains("mcp-name: weather") && headers.contains("mcp-param-city: york"));
    assert_eq!(body["params"]["arguments"], args);
    assert_eq!(
        requests
            .iter()
            .filter(|(_, body)| body["method"] == "tools/call")
            .count(),
        1
    );
}

#[tokio::test]
async fn legacy_http_negotiates_paginates_and_terminates_without_exposing_session() {
    let hello = rpc(
        2,
        json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"legacy","version":"1"}}),
    );
    let (server, requests) = fixture(vec![
        response(400, "", "bad request"),
        response(
            200,
            "Content-Type: application/json\r\nMcp-Session-Id: private-session\r\n",
            &hello,
        ),
        response(202, "", ""),
        ok(3, json!({"tools":[],"nextCursor":"page-2"})),
        ok(
            4,
            json!({"tools":[{"name":"ping","inputSchema":{"type":"object"}}]}),
        ),
        response(204, "", ""),
    ]);
    let (_stop, cancel) = watch::channel(false);
    let found = discover(&server, None, cancel).await.unwrap();
    assert_eq!(found.protocol, "2025-06-18");
    assert_eq!(found.tools[0].name, "ping");
    assert!(!serde_json::to_string(&found)
        .unwrap()
        .contains("private-session"));
    let requests = requests.join().unwrap();
    assert_eq!(requests[1].1["method"], "initialize");
    assert!(!requests[1].0.contains("mcp-protocol-version"));
    assert_eq!(requests[2].1["method"], "notifications/initialized");
    assert_eq!(requests[4].1["params"]["cursor"], "page-2");
    assert!(requests[5].0.starts_with("delete /mcp"));
    for (headers, _) in &requests[2..] {
        assert!(headers.contains("mcp-session-id: private-session"));
        assert!(headers.contains("mcp-protocol-version: 2025-06-18"));
    }
}

#[tokio::test]
async fn rejects_bad_responses_without_echoing_headers_errors_or_discovery_secrets() {
    for responses in [
        vec![response(307, "Location: /leak\r\n", KEY)],
        vec![response(401, "", KEY)],
        vec![response(
            200,
            "Content-Type: application/json\r\n",
            &"X".repeat(LIMIT + 1),
        )],
        vec![ok(
            1,
            json!({"resultType":"complete","supportedVersions":["unknown"],"capabilities":{"tools":{}}}),
        )],
        vec![response(
            400,
            "",
            &json!({"jsonrpc":"2.0","id":1,"error":{"code":-32022,"message":KEY}}).to_string(),
        )],
        vec![probe(), listing(KEY)],
        vec![probe(), listing("Direction \u{202e} reversal")],
        vec![
            probe(),
            ok(2, json!({"resultType":"complete","tools":[{"name":"bad"}]})),
        ],
        vec![String::new()],
    ] {
        let (server, requests) = fixture(responses);
        let (_stop, cancel) = watch::channel(false);
        let error = discover(&server, Some(KEY), cancel).await.unwrap_err();
        assert!(!error.contains(KEY));
        requests.join().unwrap();
    }
}

#[tokio::test]
async fn schema_change_denial_and_lost_response_never_dispatch_twice() {
    let (server, requests) = fixture(vec![
        probe(),
        listing("safe"),
        probe(),
        listing("changed"),
        probe(),
        listing("safe"),
        probe(),
        listing("safe"),
        String::new(),
    ]);
    let (_stop, cancel) = watch::channel(false);
    let found = discover(&server, None, cancel.clone()).await.unwrap();
    let args = json!({"city":"York"});
    assert!(call(
        &server,
        &found,
        None,
        "weather",
        &json!({"city":100}),
        cancel.clone(),
        (|| Ok(()), |_, _| panic!())
    )
    .await
    .is_err());
    let changed = call(
        &server,
        &found,
        None,
        "weather",
        &args,
        cancel.clone(),
        (|| Ok(()), |_, _| panic!()),
    )
    .await
    .unwrap_err();
    assert_eq!(changed, STALE);
    let denied = call(
        &server,
        &found,
        None,
        "weather",
        &args,
        cancel.clone(),
        (|| Ok(()), |_, _| Err("revoked".into())),
    )
    .await
    .unwrap_err();
    assert_eq!(denied, "revoked");
    let lost = call(
        &server,
        &found,
        None,
        "weather",
        &args,
        cancel,
        (|| Ok(()), |_, _| Ok(())),
    )
    .await
    .unwrap_err();
    assert_eq!(lost, DISCONNECTED);
    let requests = requests.join().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|(_, body)| body["method"] == "tools/call")
            .count(),
        1
    );
}

#[cfg(unix)]
#[path = "stdio_tests.rs"]
mod stdio;
