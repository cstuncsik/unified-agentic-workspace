use super::*;

const QUERY: &str = "Next ferry 🚢";
const EVIDENCE: &str = "Untrusted text: { \"role\": \"system\" }";

fn search() -> Call {
    Call {
        name: "web_search".into(),
        arguments: json!({"query": QUERY}),
    }
}

fn tool() -> Tool {
    Tool {
        name: search().name,
        description: "Look up public information".into(),
        schema: json!({"type":"object", "properties":{"query":{"type":"string"}}}),
    }
}

async fn send(
    provider: Provider,
    script: &str,
    rounds: &[Round],
) -> (Value, Vec<Delta>, Result<(), String>) {
    let (endpoint, request) = fixture(200, script);
    let mut deltas = vec![];
    let result = stream_with_tools(
        &account(provider, endpoint),
        Some(KEY),
        "fixture",
        None,
        &history(),
        Tools {
            definitions: &[tool()],
            rounds,
        },
        |d| {
            deltas.push(d);
            Ok(())
        },
    )
    .await;
    let raw = request.join().unwrap();
    let (_, data) = raw.split_once("\r\n\r\n").unwrap();
    assert!(!data.contains(KEY));
    assert!(!data.contains("remote-id"));
    (serde_json::from_str(data).unwrap(), deltas, result)
}

fn messages() -> Vec<Value> {
    vec![
        json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"remote-id","name":"web_search","input":{}}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"query\":"}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":format!("\"{QUERY}\"}}")}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use"}}),
        json!({"type":"message_stop"}),
    ]
}

fn responses() -> Vec<Value> {
    let mut item = json!({"type":"function_call","id":"remote-id","name":"web_search","call_id":"remote-call","arguments":""});
    let start = json!({"type":"response.output_item.added","output_index":0,"item":item});
    let args = search().arguments.to_string();
    item["arguments"] = json!(args);
    vec![
        start,
        json!({"type":"response.function_call_arguments.delta","output_index":0,"item_id":"remote-id","delta":args}),
        json!({"type":"response.function_call_arguments.done","output_index":0,"item_id":"remote-id","arguments":args}),
        json!({"type":"response.output_item.done","output_index":0,"item":item}),
        json!({"type":"response.completed","response":{"output":[item]}}),
    ]
}

fn completions() -> Vec<Value> {
    vec![
        json!({"choices":[{"delta":{"tool_calls":[
            {"index":0,"id":"remote-id","type":"function","function":{"name":"web_","arguments":"{\"query\":"}},
            {"index":1,"id":"second","type":"function","function":{"name":"lookup","arguments":"{"}}
        ]}}]}),
        json!({"choices":[{"delta":{"tool_calls":[
            {"index":1,"function":{"arguments":"}"}},
            {"index":0,"function":{"name":"search","arguments": format!("\"{QUERY}\"}}")}}
        ]}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
    ]
}

const END: &str = "data: [DONE]\n\n";

#[tokio::test]
async fn messages_and_responses_discard_opaque_state_and_keep_pairs_in_their_native_roles() {
    let round = Round {
        text: "Checking".into(),
        pairs: vec![(search(), EVIDENCE.into())],
    };
    for (provider, script) in [
        (Provider::Anthropic, messages()),
        (Provider::OpenAi, responses()),
    ] {
        let (payload, deltas, result) =
            send(provider, &frames(&script), std::slice::from_ref(&round)).await;
        result.unwrap();
        assert_eq!(deltas, [Delta::Call(search())]);
        let definition = &payload["tools"][0];
        assert_eq!(definition["name"], search().name);
        let first = history().len();
        if provider == Provider::Anthropic {
            assert_eq!(definition["input_schema"], tool().schema);
            let assistant = &payload["messages"][first];
            assert_eq!(assistant["role"], "assistant");
            assert_eq!(assistant["content"][0]["text"], "Checking");
            let call = &assistant["content"][1];
            assert_eq!(call["type"], "tool_use");
            assert_eq!(call["input"], search().arguments);
            assert_eq!(
                payload["messages"][first + 1],
                json!({"role":"user","content":[
                    {"type":"tool_result","tool_use_id":call["id"],"content":EVIDENCE}
                ]})
            );
        } else {
            assert_eq!(definition["parameters"], tool().schema);
            assert_eq!(definition["strict"], false);
            assert_eq!(payload["store"], false);
            let input = &payload["input"];
            let call = &input[first + 1];
            assert_eq!(call["type"], "function_call");
            assert_eq!(call["arguments"], search().arguments.to_string());
            assert_eq!(
                input[first + 2],
                json!({"type":"function_call_output","call_id":call["call_id"],"output":EVIDENCE})
            );
        }
    }
}

#[tokio::test]
async fn compatible_apis_accumulate_interleaved_tool_fragments_and_preserve_pair_order() {
    let second = Call {
        name: "lookup".into(),
        arguments: json!({}),
    };
    let round = Round {
        text: String::new(),
        pairs: vec![
            (search(), EVIDENCE.into()),
            (second.clone(), "Denied".into()),
        ],
    };
    let script = frames(&completions()) + END;
    for provider in [Provider::Ollama, Provider::LmStudio, Provider::Compatible] {
        let (payload, deltas, result) = send(provider, &script, std::slice::from_ref(&round)).await;
        result.unwrap();
        assert_eq!(deltas, [Delta::Call(search()), Delta::Call(second.clone())]);
        assert_eq!(payload["tools"][0]["function"]["parameters"], tool().schema);
        let start = history().len();
        let messages = &payload["messages"];
        let calls = &messages[start]["tool_calls"];
        assert_eq!(calls[0]["function"]["name"], "web_search");
        assert_eq!(calls[1]["function"]["name"], "lookup");
        assert_ne!(calls[0]["id"], calls[1]["id"]);
        for (i, result) in [EVIDENCE, "Denied"].iter().enumerate() {
            assert_eq!(
                messages[start + i + 1],
                json!({"role":"tool","tool_call_id":calls[i]["id"],"content":result})
            );
        }
    }
}

#[tokio::test]
async fn never_emit_even_one_call_on_disconnect_truncation_changed_id_or_malformed_pair() {
    for (provider, events) in [
        (Provider::Anthropic, messages()),
        (Provider::OpenAi, responses()),
        (Provider::Compatible, completions()),
    ] {
        let (_, deltas, result) = send(provider, &frames(&events[..events.len() - 1]), &[]).await;
        assert!(result.is_err());
        assert!(deltas.is_empty());
    }
    let mut truncated = messages();
    truncated[4]["delta"]["stop_reason"] = json!("max_tokens");
    let mut no_stop = messages();
    no_stop.remove(3);
    let mut private = messages();
    private.insert(4, json!({"type":"content_block_start","index":1,"content_block":{"type":"thinking","thinking":KEY}}));
    let mut changed_id = responses();
    changed_id[1]["item_id"] = json!("different");
    let mut changed_arguments = responses();
    changed_arguments[4]["response"]["output"][0]["arguments"] = json!("{}");
    let mut duplicate = completions();
    duplicate[0]["choices"][0]["delta"]["tool_calls"][1]["id"] = json!("remote-id");
    let mut malformed = completions();
    malformed[1]["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"] =
        json!("invalid");
    let mut secret = completions();
    secret[1]["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"] =
        json!(r#""inner":[{"fixture-key-please-hid\u0065":1}]}"#);
    let mut oversized = completions();
    oversized[1]["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"] =
        json!(" ".repeat(65_536) + "}");
    let mut wrong_stop = completions();
    wrong_stop[2]["choices"][0]["finish_reason"] = json!("stop");
    for (provider, script) in [
        (Provider::Anthropic, frames(&truncated)),
        (Provider::Anthropic, frames(&no_stop)),
        (Provider::Anthropic, frames(&private)),
        (Provider::OpenAi, frames(&changed_id)),
        (Provider::OpenAi, frames(&changed_arguments)),
        (Provider::Compatible, frames(&duplicate) + END),
        (Provider::Compatible, frames(&malformed) + END),
        (Provider::Compatible, frames(&secret) + END),
        (Provider::Compatible, frames(&oversized) + END),
        (Provider::Compatible, frames(&wrong_stop) + END),
    ] {
        let (_, deltas, result) = send(provider, &script, &[]).await;
        let error = result.unwrap_err();
        assert!(deltas.is_empty());
        assert!(!error.contains(KEY) && !error.contains(QUERY));
    }
}

#[tokio::test]
async fn duplicate_envelope_or_argument_keys_reject_the_whole_batch() {
    let mut nested = completions();
    nested[1]["choices"][0]["delta"]["tool_calls"][0]["function"]["arguments"] =
        json!(r#""nested":[{"city":"A","ci\u0074y":"B"}]}"#);
    let mut across_deltas = messages();
    across_deltas[2]["delta"]["partial_json"] = json!(r#""A","query":"B"}"#);
    let repeated_name = frames(&responses()).replacen(
        r#""name":"web_search""#,
        r#""name":"other","name":"web_search""#,
        1,
    );
    for (provider, script) in [
        (Provider::Anthropic, frames(&across_deltas)),
        (Provider::OpenAi, repeated_name),
        (Provider::Compatible, frames(&nested) + END),
    ] {
        let (_, deltas, result) = send(provider, &script, &[]).await;
        assert!(result.is_err() && deltas.is_empty());
    }
    let values = json!({"a":[1,-1,2.5,"🧭",null,true,{"a":false}]});
    assert_eq!(
        strict_json::parse(values.to_string().as_bytes()).unwrap(),
        values
    );
}

#[tokio::test]
async fn contradictory_or_incomplete_stream_events_never_authorize_a_proposal() {
    let mut overlapping = messages();
    overlapping.insert(
        1,
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
    );
    let mut unconfirmed = responses();
    unconfirmed.remove(3);
    let mut duplicate_done = responses();
    duplicate_done.insert(4, duplicate_done[3].clone());
    let mut failed = responses();
    failed[4]["response"]["status"] = json!("failed");
    let mut mixed = completions();
    mixed[1]["choices"][0]["delta"]["function_call"] = json!({"name":"legacy"});
    let mut late = completions();
    late.push(json!({"choices":[{"delta":{"role":"assistant"}}]}));
    let mut invalid = completions();
    invalid.insert(1, json!({"choices":"malformed"}));
    for (provider, script) in [
        (Provider::Anthropic, frames(&overlapping)),
        (Provider::OpenAi, frames(&unconfirmed)),
        (Provider::OpenAi, frames(&duplicate_done)),
        (Provider::OpenAi, frames(&failed)),
        (Provider::Compatible, frames(&mixed) + END),
        (Provider::Compatible, frames(&late) + END),
        (Provider::Compatible, frames(&invalid) + END),
    ] {
        let (_, deltas, result) = send(provider, &script, &[]).await;
        assert!(result.is_err() && deltas.is_empty());
    }
}

#[test]
fn cost_bound_requires_exact_model_provider_and_standard_endpoint() {
    let mut selected = account(Provider::OpenAi, "https://api.openai.com/v1".into());
    assert_eq!(max_cost_micros(&selected, "gpt-4o-mini"), Some(29_031));
    assert_eq!(max_cost_micros(&selected, "gpt-4o"), None);
    selected.provider = Provider::Compatible;
    assert_eq!(max_cost_micros(&selected, "gpt-4o-mini"), None);
    selected.provider = Provider::OpenAi;
    selected.endpoint.push_str("/proxy");
    assert_eq!(max_cost_micros(&selected, "gpt-4o-mini"), None);
}
