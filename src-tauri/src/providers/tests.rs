mod tools;

use super::*;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread::{self, JoinHandle};

/// One loopback request with a scripted response. Return the raw request so
/// tests can verify the exact destination, headers and portable context.
pub(crate) fn fixture(status: u16, body: &str) -> (String, JoinHandle<String>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let body = body.to_owned();
    let handle = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&socket);
        let mut request = String::new();
        while !request.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut request).unwrap(), 0);
        }
        let len = request
            .to_ascii_lowercase()
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
            .map(|length| length.parse().unwrap())
            .unwrap_or(0);
        reader.take(len).read_to_string(&mut request).unwrap();
        let redirect = if status == 307 {
            "Location: /unreviewed\r\n"
        } else {
            ""
        };
        write!(
            socket,
            "HTTP/1.1 {status} Fixture\r\n{redirect}\
                        Content-Type: text/event-stream\r\n\
                        Content-Length: {}\r\n\
                        Connection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        request
    });
    (endpoint, handle)
}

fn account(provider: Provider, endpoint: String) -> Account {
    Account {
        provider,
        endpoint,
        name: "Fixture".into(),
        id: "local".into(),
        revision: 1,
        has_key: matches!(provider, Provider::Anthropic | Provider::OpenAi),
        models: vec![],
        manual_models: vec![],
    }
}

fn history() -> Vec<Message> {
    [
        ("user", "Hello"),
        ("assistant", "Hi"),
        ("user", "Please continue"),
    ]
    .into_iter()
    .map(|(role, content)| Message {
        role: role.into(),
        content: content.into(),
        image: None,
    })
    .collect()
}

const KEY: &str = "fixture-key-please-hide";

fn frames(events: &[Value]) -> String {
    events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect()
}

async fn exchange(
    provider: Provider,
    model: &str,
    reasoning: Option<&str>,
    events: &str,
) -> (String, Value, Vec<Delta>) {
    let (endpoint, request) = fixture(200, events);
    let account = account(provider, endpoint);
    let mut deltas = vec![];
    stream(
        &account,
        account.has_key.then_some(KEY),
        model,
        reasoning,
        &history(),
        |d| {
            deltas.push(d);
            Ok(())
        },
    )
    .await
    .unwrap();
    let raw = request.join().unwrap();
    let (headers, data) = raw.split_once("\r\n\r\n").unwrap();
    assert!(!data.contains(KEY));
    let payload: Value = serde_json::from_str(data).unwrap();
    assert_eq!(payload["stream"], true);
    assert_eq!(payload["model"], model);
    let field = if provider == Provider::OpenAi {
        "input"
    } else {
        "messages"
    };
    assert_eq!(payload[field], json!(history()));
    (headers.to_owned(), payload, deltas)
}

#[tokio::test]
async fn anthropic_messages_merge_usage_and_only_emit_visible_text() {
    let events = frames(&[
        json!({"type":"message_start","message":{
            "id":"id","usage":{"input_tokens":37,"output_tokens":1}
        }}),
        json!({"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hidden"}}),
        json!({"type":"content_block_delta","delta":{"type":"text_delta","text":"Answer"}}),
        json!({"type":"message_delta","usage":{"output_tokens":5}}),
        json!({"type":"message_stop"}),
    ]);
    let (headers, payload, deltas) = exchange(
        Provider::Anthropic,
        "claude-sonnet-4-6",
        Some("medium"),
        &events,
    )
    .await;
    assert!(headers.starts_with("POST /v1/messages "));
    assert!(headers.contains(&format!("x-api-key: {KEY}")));
    assert!(headers.contains("anthropic-version: 2023-06-01"));
    assert!(!headers.contains("authorization:"));
    assert_eq!(payload["output_config"]["effort"], "medium");
    assert_eq!(payload["thinking"]["type"], "adaptive");
    assert_eq!(
        deltas,
        [
            Delta::Usage(Usage {
                input: Some(37),
                output: None
            }),
            Delta::Text("Answer".into()),
            Delta::Usage(Usage {
                input: Some(37),
                output: Some(5)
            }),
        ]
    );
}

#[tokio::test]
async fn openai_responses_are_stateless_and_omit_private_events() {
    let events = frames(&[
        json!({"type":"response.reasoning_text.delta","delta":"private"}),
        json!({"type":"response.output_text.delta","delta":"Hello"}),
        json!({"type":"response.output_text.done","text":"Hello"}),
        json!({"type":"response.completed","response":{"usage":{"input_tokens":13,"output_tokens":2}}}),
    ]);
    let (headers, payload, deltas) =
        exchange(Provider::OpenAi, "gpt-5", Some("low"), &events).await;
    assert!(headers.starts_with("POST /v1/responses "));
    assert!(headers.contains(&format!("authorization: Bearer {KEY}")));
    assert_eq!(payload["store"], false);
    assert_eq!(payload["reasoning"]["effort"], "low");
    assert_eq!(
        deltas,
        [
            Delta::Text("Hello".into()),
            Delta::Usage(Usage {
                input: Some(13),
                output: Some(2)
            }),
        ]
    );
}

#[tokio::test]
async fn local_servers_use_chat_completions_without_credentials_or_cloud_options() {
    let events = frames(&[
        json!({"choices":[{"delta":{"reasoning_content":"private"}}]}),
        json!({"choices":[{"delta":{"content":"Hello 🐝"}}]}),
        json!({"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":3}}),
    ]) + "data: [DONE]\n\n";
    for provider in [Provider::Ollama, Provider::LmStudio, Provider::Compatible] {
        let (headers, payload, deltas) =
            exchange(provider, "some-local-model", None, &events).await;
        assert!(headers.starts_with("POST /v1/chat/completions "));
        assert!(!headers.contains("authorization:"));
        assert!(!headers.contains("x-api-key:"));
        assert!(payload.get("reasoning").is_none());
        assert_eq!(
            deltas,
            [
                Delta::Text("Hello 🐝".into()),
                Delta::Usage(Usage {
                    input: Some(10),
                    output: Some(3)
                }),
            ]
        );
    }
}

#[test]
fn rates_and_effort_require_an_exact_model_and_provider_match() {
    assert_eq!(
        pricing(Provider::Anthropic, "claude-sonnet-4-6"),
        Some((3., 15., "2026-12-22"))
    );
    assert_eq!(
        pricing(Provider::OpenAi, "gpt-4o-mini"),
        Some((0.15, 0.60, "2026-12-22"))
    );
    assert!(pricing(Provider::OpenAi, "gpt-5-lookalike").is_none());
    assert!(pricing(Provider::Compatible, "gpt-5").is_none());
    assert!(reasoning_options(Provider::Compatible, "gpt-5").is_empty());
    assert!(reasoning_options(Provider::OpenAi, "gpt-4o").is_empty());
    assert!(reasoning_options(Provider::OpenAi, "gpt-5").contains(&"high"));
}

#[tokio::test]
async fn redirects_bad_keys_and_missing_models_return_safe_errors_without_resending() {
    for (status, hint) in [
        (307, "Redirect blocked"),
        (401, "API key"),
        (404, "model ID"),
    ] {
        let (endpoint, request) = fixture(status, &format!("Please continue: {KEY}"));
        let error = stream(
            &account(Provider::OpenAi, endpoint),
            Some(KEY),
            "missing",
            None,
            &history(),
            |_| panic!("Unexpected content"),
        )
        .await
        .unwrap_err();
        assert!(request.join().unwrap().starts_with("POST /v1/responses "));
        assert!(error.contains(hint));
        assert!(!error.contains(KEY));
        assert!(!error.contains("Please continue"));
    }
}

#[tokio::test]
async fn eof_malformed_and_error_events_preserve_only_public_partial_text() {
    for (provider, first) in [
        (
            Provider::Anthropic,
            json!({"type":"content_block_delta","delta":{"type":"text_delta","text":"Partial"}}),
        ),
        (
            Provider::OpenAi,
            json!({"type":"response.output_text.delta","delta":"Partial"}),
        ),
        (
            Provider::Compatible,
            json!({"choices":[{"delta":{"content":"Partial"}}]}),
        ),
    ] {
        for ending in [
            String::new(),
            format!("data: {KEY}\n\n"),
            format!(
                "data: {}\n\n",
                json!({"error": {"message": format!("{KEY} Please continue")}})
            ),
        ] {
            let (endpoint, request) = fixture(200, &format!("data: {first}\n\n{ending}"));
            let mut emitted = vec![];
            let error = stream(
                &account(provider, endpoint),
                Some(KEY),
                "model",
                None,
                &history(),
                |d| {
                    emitted.push(d);
                    Ok(())
                },
            )
            .await
            .unwrap_err();
            request.join().unwrap();
            assert_eq!(emitted, [Delta::Text("Partial".into())]);
            assert!(!error.contains(KEY));
            assert!(!error.contains("Please continue"));
        }
    }
}

#[tokio::test]
async fn truncated_generation_keeps_reported_usage_and_partial_reply() {
    let events = frames(&[
        json!({"type":"response.output_text.delta","delta":"Partial"}),
        json!({"type":"response.incomplete","response":{
            "incomplete_details":{"reason":"max_output_tokens"},
            "usage":{"input_tokens":32,"output_tokens":66}
        }}),
    ]);
    let (endpoint, request) = fixture(200, &events);
    let mut emitted = vec![];
    let error = stream(
        &account(Provider::OpenAi, endpoint),
        Some(KEY),
        "model",
        None,
        &history(),
        |d| {
            emitted.push(d);
            Ok(())
        },
    )
    .await
    .unwrap_err();
    request.join().unwrap();
    assert!(error.contains("token limit"));
    assert_eq!(
        emitted,
        [
            Delta::Text("Partial".into()),
            Delta::Usage(Usage {
                input: Some(32),
                output: Some(66)
            }),
        ]
    );
}

#[test]
fn images_are_inline_in_each_wire_format_and_instructions_keep_their_role() {
    let image = "data:image/png;base64,QUJD";
    let messages = [
        Message {
            role: "system".into(),
            content: "Instructions".into(),
            image: None,
        },
        Message {
            role: "user".into(),
            content: "Reference".into(),
            image: Some(image.into()),
        },
    ];
    for (provider, model) in [
        (Provider::Anthropic, "claude-sonnet-4-6"),
        (Provider::OpenAi, "gpt-4o"),
        (Provider::Ollama, "llava:latest"),
        (Provider::LmStudio, "llava"),
        (Provider::Compatible, "org/qwen3-vl"),
    ] {
        let (_, body) = wire::payload(provider, model, None, &messages).unwrap();
        let field = if provider == Provider::OpenAi {
            "input"
        } else {
            "messages"
        };
        let sequence = body[field].as_array().unwrap();
        let blocks = &sequence.last().unwrap()["content"];
        assert_eq!(blocks[0]["text"], "Reference");
        if provider == Provider::Anthropic {
            assert_eq!(body["system"], "Instructions");
            assert_eq!(sequence.len(), 1);
            assert_eq!(
                blocks[1]["source"],
                json!({"type":"base64","media_type":"image/png","data":"QUJD"})
            );
        } else {
            assert_eq!(
                sequence[0],
                json!({"role":"system","content":"Instructions"})
            );
            if provider == Provider::OpenAi {
                assert_eq!(blocks[1], json!({"type":"input_image","image_url":image}));
            } else {
                assert_eq!(
                    blocks[1],
                    json!({"type":"image_url","image_url":{"url":image}})
                );
            }
        }
        assert!(wire::payload(provider, "unknown", None, &messages).is_err());
    }
}
