//! POST-only Streamable HTTP. No redirects, implicit retries, proxy, server
//! requests, resumptions, or credentials supplied by a peer.
use super::{reply, Server, Tool, DISCONNECTED, INVALID, LIMIT, MODERN, OVERSIZE};
use crate::providers::sse::EventStream;
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{
    header::{HeaderMap, HeaderName, HeaderValue},
    Client, Method, RequestBuilder, Response,
};
use serde_json::Value;
use std::{collections::HashSet, time::Duration};

const SESSION: &str = "mcp-session-id";
const PROTOCOL: &str = "mcp-protocol-version";

pub(super) struct Http<'a> {
    client: Client,
    server: &'a Server,
    key: Option<&'a str>,
    pub session: Option<String>,
}

impl<'a> Http<'a> {
    pub fn new(server: &'a Server, key: Option<&'a str>) -> Result<Self, String> {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .connect_timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| "Could not initialize the MCP connection.")?;
        Ok(Self {
            client,
            server,
            key,
            session: None,
        })
    }

    fn request(&self, method: Method, version: &str) -> RequestBuilder {
        let mut request = self
            .client
            .request(method, &self.server.endpoint)
            .header("accept", "application/json, text/event-stream");
        if !version.is_empty() {
            request = request.header(PROTOCOL, version);
        }
        if let Some(key) = self.key {
            request = request.bearer_auth(key);
        }
        if let Some(session) = &self.session {
            // Session IDs are bearer capabilities too. Never persist or log them.
            if let Ok(mut id) = HeaderValue::from_str(session) {
                id.set_sensitive(true);
                request = request.header(SESSION, id);
            }
        }
        request
    }

    pub async fn send(
        &mut self,
        message: &Value,
        version: &str,
        tool: Option<&Tool>,
    ) -> Result<Value, String> {
        let mut request = self.request(Method::POST, version);
        let method = message["method"].as_str().ok_or(INVALID)?;
        if version == MODERN {
            request = request.header("mcp-method", method);
            if let Some(tool) = tool {
                request = request.header("mcp-name", &tool.name).headers(headers(
                    &tool.schema,
                    Some(&message["params"]["arguments"]),
                )?);
            }
        }
        let response = request
            .json(message)
            .send()
            .await
            .map_err(|_| DISCONNECTED)?;
        match response.status().as_u16() {
            200 => {}
            202 if message.get("id").is_none() => return Ok(Value::Null),
            400 if method == "server/discover" => {
                // Modern errors establish the peer speaks modern MCP. Other
                // 400s indicate a server expecting the older session handshake.
                let bytes = collect(response).await?;
                if !bytes.trim_ascii_start().starts_with(b"{") {
                    return Ok(Value::Null);
                }
                let value = crate::strict_json::parse(&bytes).map_err(|_| INVALID)?;
                return probe_error(&value);
            }
            300..=399 => return Err("MCP redirect blocked. Configure the final endpoint.".into()),
            401|403 => return Err("MCP access denied. Supply a bearer token issued for this endpoint. Interactive OAuth is unavailable.".into()),
            404 => return Err("MCP endpoint or session unavailable. Check the address and test again.".into()),
            _ => return Err("MCP request failed. Check the server's Streamable HTTP support.".into()),
        }
        if let Some(session) = response.headers().get(SESSION) {
            let s = session.to_str().map_err(|_| INVALID)?;
            if (method != "initialize" && self.session.as_deref() != Some(s))
                || s.is_empty()
                || s.len() > 1024
                || !s.bytes().all(|b| b.is_ascii_graphic())
                || response.headers().get_all(SESSION).iter().count() != 1
            {
                return Err(INVALID.into());
            }
            self.session = Some(s.to_owned());
        }
        let id = message["id"].as_u64().ok_or(INVALID)?;
        let mime = response
            .headers()
            .get("content-type")
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.split(';').next())
            .ok_or(INVALID)?
            .trim()
            .to_ascii_lowercase();
        match mime.as_str() {
            "application/json" => {
                reply(&collect(response).await?, id)?.ok_or_else(|| INVALID.into())
            }
            "text/event-stream" => sse(response, id).await,
            _ => Err(INVALID.into()),
        }
    }

    pub async fn shutdown(&self, version: &str) -> Result<(), String> {
        if self.session.is_none() {
            return Ok(());
        }
        const ERROR: &str =
            "Could not confirm MCP session cleanup. Check the server before retrying.";
        let response = self
            .request(Method::DELETE, version)
            .timeout(Duration::from_secs(1))
            .send()
            .await
            .map_err(|_| ERROR)?;
        // Legacy peers may explicitly decline client-initiated termination.
        if response.status().is_success() || matches!(response.status().as_u16(), 404 | 405) {
            Ok(())
        } else {
            Err(ERROR.into())
        }
    }
}

pub(super) fn probe_error(value: &Value) -> Result<Value, String> {
    if matches!(value["error"]["code"].as_i64(), Some(-32029..=-32020)) {
        return Err(super::UNSUPPORTED.into());
    }
    Ok(Value::Null)
}

async fn collect(mut response: Response) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| DISCONNECTED)? {
        if bytes.len() + chunk.len() > LIMIT {
            return Err(OVERSIZE.into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn sse(mut response: Response, id: u64) -> Result<Value, String> {
    let mut events = EventStream::default();
    let mut remaining = LIMIT;
    while let Some(chunk) = response.chunk().await.map_err(|_| DISCONNECTED)? {
        remaining = remaining.checked_sub(chunk.len()).ok_or(OVERSIZE)?;
        for &byte in chunk.iter() {
            if let Some(data) = events.push(byte).map_err(|_| OVERSIZE)? {
                if let Some(response) = reply(&data, id)? {
                    return Ok(response);
                }
            }
        }
    }
    Err(DISCONNECTED.into())
}

// Modern transport may mirror explicitly annotated scalar arguments to
// Mcp-Param-* headers. A schema never gets to choose arbitrary header names.
pub(super) fn headers(schema: &Value, arguments: Option<&Value>) -> Result<HeaderMap, String> {
    fn annotations(value: &Value) -> usize {
        match value {
            Value::Object(obj) => {
                usize::from(obj.contains_key("x-mcp-header"))
                    + obj.values().map(annotations).sum::<usize>()
            }
            Value::Array(arr) => arr.iter().map(annotations).sum(),
            _ => 0,
        }
    }
    fn visit(
        schema: &Value,
        args: Option<&Value>,
        names: &mut HashSet<HeaderName>,
        headers: &mut HeaderMap,
    ) -> Result<(), String> {
        let Some(properties) = schema["properties"].as_object() else {
            return Ok(());
        };
        for (name, property) in properties {
            let value = args.and_then(|v| v.get(name));
            if let Some(annotation) = property.get("x-mcp-header") {
                let suffix = annotation
                    .as_str()
                    .filter(|s| !s.is_empty() && s.len() <= 128)
                    .ok_or(INVALID)?;
                let header = HeaderName::from_bytes(format!("mcp-param-{suffix}").as_bytes())
                    .map_err(|_| INVALID)?;
                if !names.insert(header.clone())
                    || !matches!(
                        property["type"].as_str(),
                        Some("integer" | "boolean" | "string")
                    )
                {
                    return Err(INVALID.into());
                }
                if let Some(v) = value.filter(|v| !v.is_null()) {
                    let text = match v {
                        Value::String(s) => s.clone(),
                        Value::Bool(b) => b.to_string(),
                        Value::Number(n)
                            if n.as_i64().is_some_and(|x| x.unsigned_abs() < (1 << 53)) =>
                        {
                            n.to_string()
                        }
                        _ => return Err(INVALID.into()),
                    };
                    let encoded = if text.trim() != text
                        || !text.bytes().all(|b| matches!(b, 0x20..=0x7e))
                        || (text.starts_with("=?base64?") && text.ends_with("?="))
                    {
                        format!("=?base64?{}?=", STANDARD.encode(text))
                    } else {
                        text
                    };
                    let mut header_value = HeaderValue::from_str(&encoded).map_err(|_| INVALID)?;
                    header_value.set_sensitive(true);
                    headers.insert(header, header_value);
                }
            }
            visit(property, value, names, headers)?;
        }
        Ok(())
    }
    let mut names = HashSet::new();
    let mut headers = HeaderMap::new();
    visit(schema, arguments, &mut names, &mut headers)?;
    if names.len() != annotations(schema) {
        return Err(INVALID.into());
    }
    Ok(headers)
}
