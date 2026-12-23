//! Wire protocols end here. Only portable text, complete call proposals and
//! cumulative token counts reach the engine. Drop the future to stop.

use crate::accounts::{Account, Provider};
use reqwest::{header::HeaderValue, Client, Method, RequestBuilder, Response};
use serde::{Deserialize, Serialize};
use std::time::Duration;

mod calls;
mod models;
pub(crate) mod sse;
use crate::strict_json;
mod text;
mod wire;
pub use models::{max_cost_micros, pricing, reasoning_options, supports_images};
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::fixture;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Message {
    pub role: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq)]
pub struct Usage {
    pub input: Option<u64>,
    pub output: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub enum Delta {
    Text(String),
    Usage(Usage),
    Call(Call),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub schema: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Call {
    pub name: String,
    pub arguments: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Round {
    pub text: String,
    pub pairs: Vec<(Call, String)>,
}

#[derive(Default, Clone, Copy)]
pub struct Tools<'a> {
    pub definitions: &'a [Tool],
    pub rounds: &'a [Round],
}

/// Discovery and generation use the same credential binding. A redirect to
/// another origin would bypass both key confirmation and history review.
pub fn request(
    account: &Account,
    key: Option<&str>,
    method: Method,
    path: &str,
) -> Result<RequestBuilder, String> {
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(90))
        .build()
        .map_err(|_| "Could not initialize the provider connection.")?;
    let url = format!(
        "{}/{}",
        account.endpoint.trim_end_matches('/'),
        path.trim_start_matches('/')
    );
    let request = client.request(method, url);
    let key = key.filter(|value| !value.is_empty());
    if matches!(account.provider, Provider::Anthropic | Provider::OpenAi) && key.is_none() {
        return Err("Add an API key for this account in Settings.".into());
    }
    Ok(match (account.provider, key) {
        (Provider::Anthropic, Some(key)) => {
            let mut value =
                HeaderValue::from_str(key).map_err(|_| "Check the API key in Settings.")?;
            value.set_sensitive(true);
            request
                .header("x-api-key", value)
                .header("anthropic-version", "2023-06-01")
        }
        (_, Some(key)) => request.bearer_auth(key),
        (_, None) => request,
    })
}

/// Keep untrusted response bodies, headers and request URLs out of errors.
pub fn check_status(response: Response) -> Result<Response, String> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let message = match status.as_u16() {
        300..=399 => "Redirect blocked. Set the final endpoint in Settings.",
        401 | 403 => "Access denied. Check your API key and account permissions.",
        404 => "Model or endpoint not found. Check the base URL and model ID.",
        408 | 504 => "The provider timed out. Check the connection.",
        413 => "The request is too large. Try a shorter conversation.",
        429 => "Rate limit reached. Check your quota or try again later.",
        500..=599 => "The provider is unavailable. Check the server or try again later.",
        _ => "Request rejected. Check the model, endpoint and context length.",
    };
    Err(format!("HTTP {status}. {message}"))
}

#[cfg(test)]
pub async fn stream(
    account: &Account,
    key: Option<&str>,
    model: &str,
    reasoning: Option<&str>,
    messages: &[Message],
    on_delta: impl FnMut(Delta) -> Result<(), String> + Send,
) -> Result<(), String> {
    stream_with_tools(
        account,
        key,
        model,
        reasoning,
        messages,
        Tools::default(),
        on_delta,
    )
    .await
}

pub async fn stream_with_tools(
    account: &Account,
    key: Option<&str>,
    model: &str,
    reasoning: Option<&str>,
    messages: &[Message],
    tools: Tools<'_>,
    mut on_delta: impl FnMut(Delta) -> Result<(), String> + Send,
) -> Result<(), String> {
    let provider = account.provider;
    let (path, mut payload) = wire::payload(provider, model, reasoning, messages)?;
    wire::add_tools(&mut payload, provider, tools)?;
    if max_cost_micros(account, model).is_some() {
        payload["service_tier"] = "default".into();
        payload["max_output_tokens"] = models::OUTPUT_LIMIT.into();
    }
    let response = request(account, key, Method::POST, path)?
        .header("accept", "text/event-stream")
        .json(&payload)
        .send()
        .await
        .map_err(|_| "Could not reach the provider. Check the endpoint and server.")?;
    let mut response = check_status(response)?;
    let compatible = matches!(
        provider,
        Provider::Ollama | Provider::LmStudio | Provider::Compatible
    );
    let mut events = sse::EventStream::default();
    let mut calls = calls::Calls::default();
    let mut visible = text::PublicText::new(key, compatible);
    let mut usage = Usage::default();
    let mut bytes = 0;
    // A clean HTTP EOF is not proof of generation completion. Require the
    // selected protocol's terminal event, even for a locally served model.
    const INTERRUPTED: &str =
        "Connection lost before the reply finished. Check the server and try again.";
    'stream: loop {
        let chunk = response
            .chunk()
            .await
            .map_err(|_| INTERRUPTED)?
            .ok_or(INTERRUPTED)?;
        bytes += chunk.len();
        if bytes > 32 * 1024 * 1024 {
            return Err("The provider stream exceeded the 32 MiB limit.".into());
        }
        for &byte in chunk.iter() {
            let Some(data) = events.push(byte)? else {
                continue;
            };
            if compatible && data.trim_ascii() == b"[DONE]" {
                break 'stream;
            }
            let value = strict_json::parse(&data)
                .map_err(|_| "Invalid event from the provider. Check the API format.")?;
            let event = wire::parse(provider, &value)?;
            if !event.text.is_empty() {
                let output = visible.push(event.text)?;
                if !output.is_empty() {
                    on_delta(Delta::Text(output))?;
                }
            }
            if event.usage != Usage::default() {
                usage.input = event.usage.input.or(usage.input);
                usage.output = event.usage.output.or(usage.output);
                on_delta(Delta::Usage(usage))?;
            }
            if let Some(error) = event.error {
                return Err(error.into());
            }
            calls.push(provider, &value)?;
            if event.complete {
                break 'stream;
            }
        }
    }
    // Validate the whole batch before emitting even the first proposal. A
    // later fragment, error or disconnect can invalidate the entire turn.
    let proposals = calls.finish(key)?;
    let tail = visible.finish(!proposals.is_empty())?;
    if !tail.is_empty() {
        on_delta(Delta::Text(tail))?;
    }
    for proposal in proposals {
        on_delta(Delta::Call(proposal))?;
    }
    Ok(())
}
