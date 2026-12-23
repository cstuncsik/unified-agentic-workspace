//! Short-lived MCP connections. Discovery and a single approved call share
//! the same peer. Only discovery probes can fall back to an older protocol.
mod config;
mod http;
mod process;
#[cfg(test)]
pub(crate) mod tests;

pub use config::Server;
pub(crate) use config::{hash_launch, redacted, validate_agent_args};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, time::Duration};
use tokio::{sync::watch, time::timeout};

const MODERN: &str = "2026-07-28";
const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const LIMIT: usize = 512 * 1024;
const OVERSIZE: &str = "MCP response exceeded its size limit. Ask for a smaller result.";
const INVALID: &str = "Invalid MCP response. Check the server implementation.";
const DISCONNECTED: &str = "MCP connection lost. Check the server before trying again.";
const UNSUPPORTED: &str = "Incompatible MCP protocol. Check the server version.";
pub(crate) const STALE: &str =
    "The MCP server or its tools changed. Review and trust changed local commands again in Settings, then retest the connection and review permissions.";
const CANCELLED: &str = "MCP operation stopped. Check any in-flight action before trying again.";
const TIMEOUT: &str = "MCP operation timed out. Check the server before trying again.";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Discovery {
    pub launch: String,
    pub identity: String,
    pub protocol: String,
    pub tools: Vec<Tool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub schema: Value,
    pub fingerprint: String,
    pub read_only: bool,
}

#[cfg(test)]
async fn discover(
    server: &Server,
    key: Option<&str>,
    cancel: watch::Receiver<bool>,
) -> Result<Discovery, String> {
    discover_pinned(server, key, cancel, Some(&server.pin()?)).await
}

pub async fn discover_pinned(
    server: &Server,
    key: Option<&str>,
    cancel: watch::Receiver<bool>,
    expected: Option<&Discovery>,
) -> Result<Discovery, String> {
    exchange(server, key, cancel, expected, None)
        .await
        .map(|(result, _)| result)
}

type Authorize<'a> = Box<dyn FnOnce(&Discovery, &Tool) -> Result<(), String> + Send + 'a>;
struct Action<'a> {
    expected: &'a Discovery,
    name: &'a str,
    arguments: &'a Value,
    preflight: Box<dyn Fn() -> Result<(), String> + Send + 'a>,
    authorize: Authorize<'a>,
}

pub async fn call(
    server: &Server,
    expected: &Discovery,
    key: Option<&str>,
    name: &str,
    arguments: &Value,
    cancel: watch::Receiver<bool>,
    (preflight, authorize): (
        impl Fn() -> Result<(), String> + Send,
        impl FnOnce(&Discovery, &Tool) -> Result<(), String> + Send,
    ),
) -> Result<String, String> {
    let known = expected
        .tools
        .iter()
        .find(|t| t.name == name)
        .ok_or(STALE)?;
    if !arguments.is_object() || arguments.to_string().len() > 16384 {
        return Err("MCP arguments must be a JSON object up to 16 KiB.".into());
    }
    crate::schema::validate(&known.schema, arguments)?;
    let action = Action {
        expected,
        name,
        arguments,
        preflight: Box::new(preflight),
        authorize: Box::new(authorize),
    };
    exchange(server, key, cancel, Some(expected), Some(action))
        .await
        .map(|(_, output)| output)
}

async fn exchange(
    server: &Server,
    key: Option<&str>,
    mut cancel: watch::Receiver<bool>,
    expected: Option<&Discovery>,
    action: Option<Action<'_>>,
) -> Result<(Discovery, String), String> {
    server.validate()?;
    server.check_key(key)?;
    let launch = tokio::select! {
        biased;
        _ = cancel.wait_for(|stopped|*stopped) => return Err(CANCELLED.into()),
        id = timeout(Duration::from_secs(10),server.launch_id()) => id.map_err(|_|TIMEOUT)??,
    };
    // Hashing can take time. A project move, changed credential or revoked
    // permission during verification must prevent even opening the connection.
    if expected.map_or(server.stdio(), |pin| pin.launch != launch) {
        return Err(STALE.into());
    }
    if let Some(a) = &action {
        (a.preflight)()?;
    }
    if *cancel.borrow() || cancel.has_changed().is_err() {
        return Err(CANCELLED.into());
    }
    let peer = if server.stdio() {
        Peer::Local(Box::new(process::Process::spawn(server, key)?))
    } else {
        Peer::Remote(http::Http::new(server, key)?)
    };
    let mut session = Session {
        peer,
        version: MODERN,
        seq: 0,
        pending: None,
        cancel: cancel.clone(),
        key,
    };
    let result = tokio::select! {
        biased;
        _ = cancel.wait_for(|stopped|*stopped) => Err(CANCELLED.into()),
        result = timeout(Duration::from_secs(30),session.run(launch,action)) => result.unwrap_or_else(|_|Err(TIMEOUT.into())),
    };
    session.shutdown().await?;
    result
}

enum Peer<'a> {
    Local(Box<process::Process>),
    Remote(http::Http<'a>),
}

struct Session<'a> {
    peer: Peer<'a>,
    version: &'static str,
    seq: u64,
    pending: Option<u64>,
    cancel: watch::Receiver<bool>,
    key: Option<&'a str>,
}

impl Session<'_> {
    async fn send(&mut self, message: Value, tool: Option<&Tool>) -> Result<Value, String> {
        match &mut self.peer {
            Peer::Local(process) => process.send(&message).await,
            Peer::Remote(http) => http.send(&message, self.version, tool).await,
        }
    }

    fn scrub(&self, text: String) -> String {
        let session = match &self.peer {
            Peer::Remote(http) => http.session.as_deref(),
            _ => None,
        };
        config::redacted(text, self.key, session)
    }

    async fn request(
        &mut self,
        method: &str,
        mut params: Value,
        tool: Option<&Tool>,
    ) -> Result<Value, String> {
        if self.version == MODERN {
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": MODERN,
                "io.modelcontextprotocol/clientInfo": client(),
                "io.modelcontextprotocol/clientCapabilities": {},
            });
        }
        if *self.cancel.borrow() || self.cancel.has_changed().is_err() {
            return Err(CANCELLED.into());
        }
        self.seq += 1;
        if method != "initialize" {
            self.pending = Some(self.seq);
        }
        let message = json!({"jsonrpc":"2.0","id":self.seq,"method":method,"params":params});
        let response = self.send(message, tool).await?;
        self.pending = None;
        if method == "server/discover" && (response.is_null() || response.get("error").is_some()) {
            return http::probe_error(&response);
        }
        if response.get("error").is_some() {
            return Err(
                "The MCP server rejected the request. Check its configuration and permissions."
                    .into(),
            );
        }
        let result = &response["result"];
        match result["resultType"].as_str() {
            Some("complete") => (),
            Some("input_required") => {
                return Err(
                    "This server requires interactive MCP input, which UAW cannot supply.".into(),
                )
            }
            _ if self.version != MODERN && result.get("resultType").is_none() => (),
            _ => return Err(INVALID.into()),
        }
        Ok(result.clone())
    }

    async fn negotiate(&mut self, launch: &str) -> Result<String, String> {
        let mut hello = self.request("server/discover", json!({}), None).await?;
        let info = if hello.is_null() {
            self.version = "";
            hello = self
                .request(
                    "initialize",
                    json!({
                        "protocolVersion":LEGACY[0],"clientInfo":client(),"capabilities":{}
                    }),
                    None,
                )
                .await?;
            self.version = LEGACY
                .into_iter()
                .find(|v| hello["protocolVersion"] == *v)
                .ok_or(UNSUPPORTED)?;
            self.send(
                json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                None,
            )
            .await?;
            &hello["serverInfo"]
        } else {
            if !hello["supportedVersions"]
                .as_array()
                .is_some_and(|v| v.iter().any(|s| s == MODERN))
            {
                return Err(UNSUPPORTED.into());
            }
            &hello["_meta"]["io.modelcontextprotocol/serverInfo"]
        };
        if !hello["capabilities"]["tools"].is_object() {
            return Err("This MCP server does not advertise tools.".into());
        }
        // serverInfo is self-reported and never sufficient to establish trust.
        // Hash it alongside the local launch pin or reviewed HTTP endpoint.
        Ok(fingerprint(&json!([launch, self.version, info])))
    }

    async fn run(
        &mut self,
        launch: String,
        action: Option<Action<'_>>,
    ) -> Result<(Discovery, String), String> {
        let identity = self.negotiate(&launch).await?;
        let mut tools = BTreeMap::new();
        let mut output_schema = None;
        let mut params = json!({});
        let mut remaining = LIMIT;
        for page in 0..16 {
            let result = self.request("tools/list", params, None).await?;
            let data = result.to_string();
            remaining = remaining.checked_sub(data.len()).ok_or(OVERSIZE)?;
            if self.scrub(data.clone()) != data || data.chars().any(config::bidi) {
                return Err(
                    "MCP discovery returned unsafe metadata. Check for credentials or invisible direction controls."
                        .into(),
                );
            }
            for raw in result["tools"].as_array().ok_or(INVALID)? {
                let tool = parse_tool(raw, &identity)?;
                if self.version == MODERN
                    && matches!(self.peer, Peer::Remote(_))
                    && http::headers(&tool.schema, None).is_err()
                {
                    // The protocol explicitly excludes invalid header annotations.
                    continue;
                }
                if action.as_ref().is_some_and(|a| a.name == tool.name) {
                    output_schema = raw.get("outputSchema").cloned();
                }
                if tools.insert(tool.name.clone(), tool).is_some() {
                    return Err(INVALID.into());
                }
                if tools.len() > 256 {
                    return Err(OVERSIZE.into());
                }
            }
            match result.get("nextCursor") {
                None | Some(Value::Null) => break,
                Some(Value::String(cursor))
                    if !cursor.is_empty() && cursor.len() <= 2048 && page < 15 =>
                {
                    params = json!({"cursor":cursor});
                }
                _ => return Err(INVALID.into()),
            }
        }
        let found = Discovery {
            launch,
            identity,
            protocol: self.version.into(),
            tools: tools.into_values().collect(),
        };
        let Some(action) = action else {
            return Ok((found, String::new()));
        };
        if action.expected != &found {
            return Err(STALE.into());
        }
        let tool = found
            .tools
            .iter()
            .find(|tool| tool.name == action.name)
            .ok_or(STALE)?;
        let params = json!({"name":tool.name,"arguments":action.arguments});
        (action.authorize)(&found, tool)?;
        // This side effect has exactly one dispatch site. An ambiguous response
        // is never reissued, including on auth/session/version errors.
        let result = self.request("tools/call", params, Some(tool)).await?;
        let output = self.scrub(render(&result, output_schema.as_ref())?);
        Ok((found, output))
    }

    async fn shutdown(&mut self) -> Result<(), String> {
        if let Some(id) = self.pending.take() {
            // Modern HTTP uses the closed response stream itself as cancellation.
            if self.version != MODERN || matches!(self.peer, Peer::Local(_)) {
                let stopped = json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":id}});
                let _ = timeout(Duration::from_millis(200), self.send(stopped, None)).await;
            }
        }
        match &mut self.peer {
            Peer::Local(process) => process.shutdown().await,
            Peer::Remote(http) => http.shutdown(self.version).await,
        }
    }
}

fn client() -> Value {
    json!({"name":"UAW","version":env!("CARGO_PKG_VERSION")})
}

fn fingerprint(value: &Value) -> String {
    format!("{:x}", Sha256::digest(value.to_string().as_bytes()))
}

fn parse_tool(raw: &Value, identity: &str) -> Result<Tool, String> {
    let name = raw["name"]
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        })
        .ok_or(INVALID)?;
    let description = match raw.get("description") {
        None => "",
        Some(Value::String(s)) if s.len() <= 8192 => s,
        _ => return Err(INVALID.into()),
    };
    if raw["inputSchema"]["type"] != "object" {
        return Err(INVALID.into());
    }
    if let Some(output) = raw.get("outputSchema") {
        crate::schema::compile(output)?;
    }
    let hint = &raw["annotations"];
    Ok(Tool {
        name: name.into(),
        description: description.into(),
        schema: raw["inputSchema"].clone(),
        fingerprint: fingerprint(&json!([identity, raw])),
        read_only: hint["readOnlyHint"] == true && hint["destructiveHint"] != true,
    })
}

fn render(result: &Value, schema: Option<&Value>) -> Result<String, String> {
    match result.get("isError") {
        Some(Value::Bool(true)) => {
            return Err("The MCP tool reported an error. Check the request and server.".into())
        }
        None | Some(Value::Bool(false)) => (),
        _ => return Err(INVALID.into()),
    }
    let mut parts = Vec::new();
    for block in result["content"].as_array().ok_or(INVALID)? {
        if block["type"] != "text" {
            return Err(
                "This MCP result contains unsupported media or resources. Request text or JSON."
                    .into(),
            );
        }
        parts.push(block["text"].as_str().ok_or(INVALID)?.to_owned());
    }
    let structured = result.get("structuredContent");
    if let Some(schema) = schema {
        crate::schema::validate(schema, structured.ok_or(INVALID)?)?;
    }
    if let Some(data) = structured {
        let text = data.to_string();
        if !parts.contains(&text) {
            parts.push(text);
        }
    }
    let output = parts.join("\n");
    if output.len() > 32768 {
        return Err(OVERSIZE.into());
    }
    if output.trim().is_empty() {
        return Err(INVALID.into());
    }
    Ok(output)
}

fn reply(bytes: &[u8], id: u64) -> Result<Option<Value>, String> {
    let value = crate::strict_json::parse(bytes).map_err(|_| INVALID)?;
    if value["jsonrpc"] != "2.0" {
        return Err(INVALID.into());
    }
    if let Some(method) = value.get("method") {
        if value.get("id").is_some()
            || value.get("result").is_some()
            || value.get("error").is_some()
        {
            return Err(INVALID.into());
        }
        return match method.as_str() {
            Some("notifications/message" | "notifications/progress") => Ok(None),
            Some("notifications/tools/list_changed") => Err(STALE.into()),
            _ => Err(INVALID.into()),
        };
    }
    if value["id"].as_u64() != Some(id)
        || value.get("result").is_some() == value.get("error").is_some()
        || !(value["result"].is_object() || value["error"]["code"].is_i64())
    {
        return Err(INVALID.into());
    }
    Ok(Some(value))
}
