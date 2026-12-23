use super::{Message, Provider, Usage};
use serde_json::{json, Value};

// Never forward local part identifiers, source metadata, or a remote URL.
// Images originate only in validated profile blobs.
fn portable(provider: Provider, message: &Message) -> Result<Value, String> {
    let Some(url) = &message.image else {
        return Ok(json!(message));
    };
    let (mime, data) = url
        .strip_prefix("data:")
        .and_then(|s| s.split_once(";base64,"))
        .filter(|(mime, _)| matches!(*mime, "image/jpeg" | "image/png"))
        .ok_or("This image cannot be sent. Replace it with a PNG or JPEG.")?;
    let (format, image) = match provider {
        Provider::Anthropic => (
            "text",
            json!({"type":"image","source":{
                "type":"base64","media_type":mime,"data":data
            }}),
        ),
        Provider::OpenAi => ("input_text", json!({"type":"input_image","image_url":url})),
        _ => ("text", json!({"type":"image_url","image_url":{"url":url}})),
    };
    Ok(json!({"role":message.role,"content":[
        {"type":format,"text":message.content},image
    ]}))
}

pub(super) fn payload(
    provider: Provider,
    model: &str,
    reasoning: Option<&str>,
    messages: &[Message],
) -> Result<(&'static str, Value), String> {
    let mut body = json!({"model": model, "stream": true});
    let mut input = Vec::with_capacity(messages.len());
    for message in messages {
        if message.image.is_some() && !super::supports_images(provider, model) {
            return Err("Choose a vision model or exclude the image.".into());
        }
        if message.role == "system" && provider == Provider::Anthropic {
            body["system"] = json!(message.content);
        } else {
            input.push(portable(provider, message)?);
        }
    }
    let path = match provider {
        Provider::Anthropic => {
            body["messages"] = Value::Array(input);
            body["max_tokens"] = json!(8192);
            if let Some(effort) = reasoning {
                body["output_config"] = json!({"effort": effort});
                // The output budget includes hidden thinking. Opus 4.5
                // predates adaptive thinking and needs an explicit budget.
                body["max_tokens"] = json!(16_384);
                body["thinking"] = if model.starts_with("claude-opus-4-5") {
                    let tokens = match effort {
                        "low" => 1024,
                        "medium" => 4096,
                        _ => 8192,
                    };
                    json!({"type": "enabled", "budget_tokens": tokens})
                } else {
                    json!({"type": "adaptive"})
                };
            }
            "messages"
        }
        Provider::OpenAi => {
            body["input"] = Value::Array(input);
            body["store"] = json!(false);
            if let Some(effort) = reasoning {
                body["reasoning"] = json!({"effort": effort});
            }
            "responses"
        }
        Provider::Ollama | Provider::LmStudio | Provider::Compatible => {
            body["messages"] = Value::Array(input);
            // Keep generic servers on the common subset. Some reject
            // optional parameters and we cannot retry a billed request.
            if provider == Provider::Ollama {
                body["stream_options"] = json!({"include_usage": true});
            }
            "chat/completions"
        }
    };
    Ok((path, body))
}

const TRUNCATED: &str = "The model reached its token limit. Try a shorter request.";
const FAILED: &str = "The provider stopped the stream. Check model access and server availability.";
const MALFORMED: &str = "The provider sent an invalid stream. Check the endpoint and API format.";

#[derive(Default)]
pub(super) struct Event<'a> {
    pub text: &'a str,
    pub usage: Usage,
    pub complete: bool,
    pub error: Option<&'static str>,
}

pub(super) fn parse(provider: Provider, data: &Value) -> Result<Event<'_>, String> {
    let kind = data["type"].as_str().unwrap_or_default();
    if !data["error"].is_null() || kind == "error" {
        return Err(FAILED.into());
    }
    let mut event = Event::default();
    match provider {
        Provider::Anthropic => match kind {
            "message_start" => {
                // Initial output_tokens is provisional. Use the cumulative
                // count in message_delta, even after multiple text blocks.
                event.usage.input = input_tokens(&data["message"]["usage"]);
            }
            "content_block_start" if data["content_block"]["type"] == "text" => {
                event.text = data["content_block"]["text"].as_str().unwrap_or_default();
            }
            "content_block_delta" if data["delta"]["type"] == "text_delta" => {
                event.text = data["delta"]["text"].as_str().ok_or(MALFORMED)?;
            }
            "message_delta" => {
                event.usage.input = input_tokens(&data["usage"]);
                event.usage.output = data["usage"]["output_tokens"].as_u64();
                event.error = match data["delta"]["stop_reason"].as_str() {
                    Some("max_tokens" | "model_context_window_exceeded") => Some(TRUNCATED),
                    Some("tool_use" | "pause_turn") => Some(FAILED),
                    _ => None,
                };
            }
            "message_stop" => event.complete = true,
            _ => {}
        },
        Provider::OpenAi => match kind {
            "response.output_text.delta" | "response.refusal.delta" => {
                event.text = data["delta"].as_str().ok_or(MALFORMED)?;
            }
            "response.completed" | "response.incomplete" | "response.failed" => {
                let response = &data["response"];
                event.usage.input = response["usage"]["input_tokens"].as_u64();
                event.usage.output = response["usage"]["output_tokens"].as_u64();
                event.complete = kind == "response.completed";
                if !event.complete {
                    event.error = Some(
                        if response["incomplete_details"]["reason"] == "max_output_tokens" {
                            TRUNCATED
                        } else {
                            FAILED
                        },
                    );
                }
            }
            _ => {}
        },
        Provider::Ollama | Provider::LmStudio | Provider::Compatible => {
            let choice = &data["choices"][0];
            event.text = choice["delta"]["content"].as_str().unwrap_or_default();
            event.usage.input = data["usage"]["prompt_tokens"].as_u64();
            event.usage.output = data["usage"]["completion_tokens"].as_u64();
            event.error = match choice["finish_reason"].as_str() {
                Some("length") => Some(TRUNCATED),
                Some("content_filter" | "tool_calls" | "function_call" | "error") => Some(FAILED),
                _ => None,
            };
            // [DONE] follows finish_reason and the optional usage chunk.
        }
    }
    Ok(event)
}

fn input_tokens(usage: &Value) -> Option<u64> {
    usage["input_tokens"]
        .as_u64()?
        .checked_add(usage["cache_read_input_tokens"].as_u64().unwrap_or(0))?
        .checked_add(usage["cache_creation_input_tokens"].as_u64().unwrap_or(0))
}
