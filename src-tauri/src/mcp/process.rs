//! Each connection owns one process group or Windows Job Object. Neither the
//! shell nor the user's inherited environment participates in RPC dispatch.
use super::{reply, Server, DISCONNECTED, LIMIT, OVERSIZE};
use crate::agents::process::OwnedProcess;
use serde_json::Value;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{ChildStdin, ChildStdout, Command},
    time::timeout,
};

const START: &str =
    "Could not start the MCP server. Check the executable, permissions and arguments.";
const CLEANUP: &str =
    "Could not confirm MCP process cleanup. Check the server before trying again.";

pub(super) struct Process {
    owned: OwnedProcess,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Process {
    pub fn spawn(server: &Server, key: Option<&str>) -> Result<Self, String> {
        let mut cmd = Command::new(&server.endpoint);
        cmd.current_dir(Path::new(&server.endpoint).parent().ok_or(START)?)
            .args(&server.args)
            .env_clear()
            .envs(&server.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if let (Some(name), Some(key)) = (&server.secret_env, key) {
            cmd.env(name, key);
        }
        let mut owned = OwnedProcess::spawn(cmd).map_err(|_| START)?;
        let input = owned.child.stdin.take();
        let output = BufReader::new(owned.child.stdout.take().ok_or(START)?);
        Ok(Self {
            owned,
            input,
            output,
        })
    }

    pub async fn send(&mut self, message: &Value) -> Result<Value, String> {
        let mut bytes = serde_json::to_vec(message).map_err(|_| DISCONNECTED)?;
        bytes.push(b'\n');
        self.input
            .as_mut()
            .ok_or(DISCONNECTED)?
            .write_all(&bytes)
            .await
            .map_err(|_| DISCONNECTED)?;
        let Some(id) = message["id"].as_u64() else {
            return Ok(Value::Null);
        };
        let read = self.receive(id);
        if message["method"] == "server/discover" {
            // Some pre-2026 servers silently ignore requests before initialize.
            return timeout(Duration::from_secs(2), read)
                .await
                .unwrap_or(Ok(Value::Null));
        }
        read.await
    }

    async fn receive(&mut self, id: u64) -> Result<Value, String> {
        let mut remaining = LIMIT;
        loop {
            let mut line = Vec::new();
            let n = (&mut self.output)
                .take(remaining as u64 + 1)
                .read_until(b'\n', &mut line)
                .await
                .map_err(|_| DISCONNECTED)?;
            remaining = remaining.checked_sub(n).ok_or(OVERSIZE)?;
            if !line.ends_with(b"\n") {
                return Err(DISCONNECTED.into());
            }
            if let Some(response) = reply(&line, id)? {
                return Ok(response);
            }
        }
    }

    pub async fn shutdown(&mut self) -> Result<(), String> {
        self.input.take();
        self.owned.shutdown().await.map_err(|_| CLEANUP.to_owned())
    }
}
