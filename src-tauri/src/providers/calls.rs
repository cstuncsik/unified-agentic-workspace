//! Accumulate provider fragments by their declared index. A finish event
//! commits the batch only after every call and its JSON envelope agree.
//! Never infer a call from text or expose the provider's IDs to the engine.
use super::{Call, Provider};
use serde_json::Value;
use std::collections::BTreeMap;

const MALFORMED: &str = "Incomplete or conflicting tool call. Check the model's tool support.";
const LIMIT: &str = "The provider exceeded 16 calls or 64 KiB of arguments per call.";
const REASONING: &str = "This tool request requires private reasoning state. Choose a model without reasoning or turn off reasoning and try again.";

#[derive(Default)]
pub(super) struct Calls {
    pending: BTreeMap<u64, Fragment>,
    tool_stop: Option<bool>,
    private_state: bool,
    last_block: Option<u64>,
}

#[derive(PartialEq)]
enum Stage {
    Streaming,
    ArgumentsDone,
    Complete,
}

struct Fragment {
    id: String,
    // Responses events distinguish item ID (stream) from call ID (result).
    item_id: Option<String>,
    name: String,
    arguments: String,
    stage: Stage,
}

fn identifier(value: &Value) -> Result<&str, String> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
        .ok_or_else(|| MALFORMED.into())
}

fn index(value: &Value) -> Result<u64, String> {
    value.as_u64().ok_or_else(|| MALFORMED.into())
}

impl Fragment {
    fn append(&mut self, name: &str, arguments: &str) -> Result<(), String> {
        if self.stage != Stage::Streaming || self.name.len() + name.len() > 64 {
            return Err(MALFORMED.into());
        }
        if self.arguments.len() + arguments.len() > 64 * 1024 {
            return Err(LIMIT.into());
        }
        self.name.push_str(name);
        self.arguments.push_str(arguments);
        Ok(())
    }

    fn proposal(self, key: Option<&str>) -> Result<Call, String> {
        if self.name.is_empty()
            || !self
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(MALFORMED.into());
        }
        let arguments =
            super::strict_json::parse(self.arguments.as_bytes()).map_err(|_| MALFORMED)?;
        if !arguments.is_object() {
            return Err(MALFORMED.into());
        }
        if key.is_some_and(|s| !s.is_empty() && (self.name.contains(s) || echoes(&arguments, s))) {
            return Err("The provider returned your API key in a tool call. Check the endpoint and rotate the key.".into());
        }
        Ok(Call {
            name: self.name,
            arguments,
        })
    }

    fn matches(&self, item: &Value) -> bool {
        item["call_id"] == self.id
            && item["id"].as_str() == self.item_id.as_deref()
            && item["name"] == self.name
            && item["arguments"] == self.arguments
            && (item["status"].is_null() || item["status"] == "completed")
    }
}

use crate::strict_json::echoes;

impl Calls {
    fn start(
        &mut self,
        at: u64,
        id: &Value,
        item_id: Option<&Value>,
        name: &str,
    ) -> Result<(), String> {
        if self.pending.len() >= 16 {
            return Err(LIMIT.into());
        }
        let id = identifier(id)?.to_owned();
        let item_id = item_id.map(identifier).transpose()?.map(String::from);
        if self.tool_stop.is_some()
            || self.pending.contains_key(&at)
            || name.len() > 64
            || self
                .pending
                .values()
                .any(|p| p.id == id || (item_id.is_some() && p.item_id == item_id))
        {
            return Err(MALFORMED.into());
        }
        self.pending.insert(
            at,
            Fragment {
                id,
                item_id,
                name: name.into(),
                arguments: String::new(),
                stage: Stage::Streaming,
            },
        );
        Ok(())
    }

    fn stop(&mut self, tool_stop: bool) -> Result<(), String> {
        if self.tool_stop.replace(tool_stop).is_some() {
            return Err(MALFORMED.into());
        }
        Ok(())
    }

    pub(super) fn push(&mut self, provider: Provider, data: &Value) -> Result<(), String> {
        match provider {
            Provider::Anthropic => self.messages(data),
            Provider::OpenAi => self.responses(data),
            _ => self.completions(data),
        }
    }

    fn messages(&mut self, data: &Value) -> Result<(), String> {
        let block = &data["content_block"];
        let delta = &data["delta"];
        if data["type"] == "content_block_start" && !data["index"].is_null() {
            let at = index(&data["index"])?;
            if self.last_block.is_some_and(|last| at <= last)
                || self.pending.values().any(|p| p.stage != Stage::Complete)
                || self.tool_stop.is_some()
            {
                return Err(MALFORMED.into());
            }
            self.last_block = Some(at);
        }
        match data["type"].as_str() {
            Some("content_block_start") => match block["type"].as_str() {
                Some("tool_use") => {
                    if !block["input"].as_object().is_some_and(|v| v.is_empty()) {
                        return Err(MALFORMED.into());
                    }
                    self.start(
                        index(&data["index"])?,
                        &block["id"],
                        None,
                        identifier(&block["name"])?,
                    )?;
                }
                Some("thinking" | "redacted_thinking") => self.private_state = true,
                Some("server_tool_use") => return Err(MALFORMED.into()),
                _ => {}
            },
            Some("content_block_delta") if delta["type"] == "input_json_delta" => {
                let part = self
                    .pending
                    .get_mut(&index(&data["index"])?)
                    .ok_or(MALFORMED)?;
                part.append("", delta["partial_json"].as_str().ok_or(MALFORMED)?)?;
            }
            Some("content_block_delta") => {
                if !self.pending.is_empty() && self.pending.contains_key(&index(&data["index"])?) {
                    return Err(MALFORMED.into());
                }
                if matches!(
                    delta["type"].as_str(),
                    Some("thinking_delta" | "signature_delta")
                ) {
                    self.private_state = true;
                }
            }
            Some("content_block_stop") => {
                if let Some(part) = self.pending.get_mut(&index(&data["index"])?) {
                    if part.stage != Stage::Streaming {
                        return Err(MALFORMED.into());
                    }
                    // A no-argument tool can have an empty initial object and no deltas.
                    if part.arguments.is_empty() {
                        part.arguments.push_str("{}");
                    }
                    part.stage = Stage::Complete;
                }
            }
            Some("message_delta") if !delta["stop_reason"].is_null() => {
                if self.pending.values().any(|p| p.stage != Stage::Complete) {
                    return Err(MALFORMED.into());
                }
                self.stop(delta["stop_reason"] == "tool_use")?;
            }
            _ => {}
        }
        Ok(())
    }

    fn responses(&mut self, data: &Value) -> Result<(), String> {
        let item = &data["item"];
        let at = || index(&data["output_index"]);
        match data["type"].as_str() {
            Some("response.output_item.added" | "response.output_item.done")
                if item["type"] != "function_call" =>
            {
                if self.pending.contains_key(&at()?) {
                    return Err(MALFORMED.into());
                }
                if item["type"] == "reasoning" {
                    self.private_state = true;
                }
            }
            Some("response.output_item.added") if item["type"] == "function_call" => {
                if item["arguments"] != "" {
                    return Err(MALFORMED.into());
                }
                self.start(
                    at()?,
                    &item["call_id"],
                    Some(&item["id"]),
                    identifier(&item["name"])?,
                )?;
            }
            Some(
                "response.function_call_arguments.delta" | "response.function_call_arguments.done",
            ) => {
                let part = self.pending.get_mut(&at()?).ok_or(MALFORMED)?;
                if data["item_id"].as_str() != part.item_id.as_deref()
                    || part.stage != Stage::Streaming
                {
                    return Err(MALFORMED.into());
                }
                if data["type"] == "response.function_call_arguments.delta" {
                    part.append("", data["delta"].as_str().ok_or(MALFORMED)?)?;
                } else {
                    if data["arguments"] != part.arguments
                        || (!data["name"].is_null() && data["name"] != part.name)
                    {
                        return Err(MALFORMED.into());
                    }
                    part.stage = Stage::ArgumentsDone;
                }
            }
            Some("response.output_item.done") if item["type"] == "function_call" => {
                let part = self.pending.get_mut(&at()?).ok_or(MALFORMED)?;
                if part.stage != Stage::ArgumentsDone || !part.matches(item) {
                    return Err(MALFORMED.into());
                }
                part.stage = Stage::Complete;
            }
            Some("response.completed") => {
                // Check the entire terminal snapshot against the preceding
                // deltas. Do not replay other response items or remote IDs.
                let mut count = 0;
                if let Some(items) = data["response"]["output"].as_array() {
                    for (i, item) in items.iter().enumerate() {
                        if item["type"] == "reasoning" {
                            self.private_state = true;
                        }
                        if item["type"] == "function_call" {
                            let part = self.pending.get(&(i as u64)).ok_or(MALFORMED)?;
                            if part.stage != Stage::Complete || !part.matches(item) {
                                return Err(MALFORMED.into());
                            }
                            count += 1;
                        }
                    }
                }
                if count != self.pending.len() {
                    return Err(MALFORMED.into());
                }
                self.stop(count > 0)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn completions(&mut self, data: &Value) -> Result<(), String> {
        let choices = data["choices"].as_array().ok_or(MALFORMED)?;
        if choices.is_empty() && data["usage"].is_object() {
            return Ok(());
        }
        let [choice] = choices.as_slice() else {
            return Err(MALFORMED.into());
        };
        if !choice.is_object()
            || self.tool_stop.is_some()
            || !choice["delta"]["function_call"].is_null()
            || (!choice["index"].is_null() && choice["index"] != 0)
        {
            return Err(MALFORMED.into());
        }
        let calls = &choice["delta"]["tool_calls"];
        if !calls.is_null() {
            for call in calls.as_array().ok_or(MALFORMED)? {
                if !call["type"].is_null() && call["type"] != "function" {
                    return Err(MALFORMED.into());
                }
                let at = index(&call["index"])?;
                if !call["id"].is_null() {
                    self.start(at, &call["id"], None, "")?;
                }
                let function = call["function"].as_object().ok_or(MALFORMED)?;
                let fragment = |field| match function.get(field) {
                    Some(value) if !value.is_null() => value.as_str().ok_or(MALFORMED),
                    _ => Ok(""),
                };
                self.pending
                    .get_mut(&at)
                    .ok_or(MALFORMED)?
                    .append(fragment("name")?, fragment("arguments")?)?;
            }
        }
        if !choice["finish_reason"].is_null() {
            if self
                .pending
                .keys()
                .copied()
                .ne(0..self.pending.len() as u64)
            {
                return Err(MALFORMED.into());
            }
            self.stop(choice["finish_reason"] == "tool_calls")?;
        }
        Ok(())
    }

    pub(super) fn finish(self, key: Option<&str>) -> Result<Vec<Call>, String> {
        if self.tool_stop.unwrap_or(false) == self.pending.is_empty() {
            return Err(MALFORMED.into());
        }
        if self.private_state && !self.pending.is_empty() {
            return Err(REASONING.into());
        }
        self.pending
            .into_values()
            .map(|part| part.proposal(key))
            .collect()
    }
}
