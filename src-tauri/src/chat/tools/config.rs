//! Project grants are scoped to a pinned discovery, never just a server-provided name.
use super::{safe, search, sql, Engine, DATABASE};
use crate::{
    accounts,
    mcp::{self, Discovery, Server},
    schema,
    util::new_id,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const STALE: &str = "The integration changed. Refresh Settings and review its tools again.";
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edit {
    id: Option<String>,
    revision: Option<i64>,
    name: String,
    kind: String,
    server: Server,
    #[serde(default)]
    trusted: bool,
    key: Option<String>,
    #[serde(default)]
    clear_key: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Integration {
    pub(super) id: String,
    pub(super) revision: i64,
    pub(super) name: String,
    pub(super) kind: String,
    pub(super) server: Server,
    has_key: bool,
    protocol: String,
    pub(super) tools: Vec<Tool>,
    #[serde(skip)]
    key_ref: Option<String>,
    #[serde(skip)]
    pub(super) discovery: Option<Discovery>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(super) struct Tool {
    #[serde(flatten)]
    pub definition: mcp::Tool,
    pub permission: String,
    pub arguments: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Permission {
    id: String,
    revision: i64,
    project_id: Option<String>,
    name: String,
    fingerprint: String,
    permission: String,
    arguments: Option<Value>,
    arguments_text: Option<String>,
}

pub(super) fn get(db: &Connection, id: &str, project: Option<&str>) -> Result<Integration, String> {
    let mut integration = db
        .query_row(
            "SELECT name,kind,revision,server,key_ref,discovery FROM integrations WHERE id=?1",
            [id],
            |r| {
                let key_ref: Option<String> = r.get(4)?;
                let discovery: Option<Discovery> = r
                    .get::<_, Option<String>>(5)?
                    .map(|json| serde_json::from_str(&json))
                    .transpose()
                    .map_err(|_| rusqlite::Error::InvalidQuery)?;
                Ok(Integration {
                    id: id.to_owned(),
                    name: r.get(0)?,
                    kind: r.get(1)?,
                    revision: r.get(2)?,
                    server: serde_json::from_str(&r.get::<_, String>(3)?)
                        .map_err(|_| rusqlite::Error::InvalidQuery)?,
                    has_key: key_ref.is_some(),
                    key_ref,
                    protocol: discovery
                        .as_ref()
                        .map(|d| d.protocol.clone())
                        .unwrap_or_default(),
                    discovery,
                    tools: vec![],
                })
            },
        )
        .map_err(|_| STALE)?;
    if let Some(found) = &integration.discovery {
        let mut query=db.prepare_cached("SELECT mode,arguments FROM permissions WHERE integration=?1 AND project IS ?2 AND name=?3 AND fingerprint=?4").map_err(sql)?;
        for def in &found.tools {
            let (permission, args) = query
                .query_row(params![id, project, def.name, def.fingerprint], |r| {
                    Ok((r.get(0)?, r.get::<_, Option<String>>(1)?))
                })
                .optional()
                .map_err(sql)?
                .unwrap_or(("off".into(), None));
            integration.tools.push(Tool {
                definition: def.clone(),
                permission,
                arguments: args
                    .map(|v| serde_json::from_str(&v))
                    .transpose()
                    .map_err(|_| DATABASE)?,
            });
        }
    }
    Ok(integration)
}

pub(super) fn list(db: &Connection, project: Option<&str>) -> Result<Vec<Integration>, String> {
    let mut q = db
        .prepare("SELECT id FROM integrations ORDER BY rowid")
        .map_err(sql)?;
    let rows = q.query_map([], |r| r.get::<_, String>(0)).map_err(sql)?;
    rows.map(|id| get(db, &id.map_err(sql)?, project)).collect()
}

fn current(db: &Connection, id: &str, revision: i64) -> Result<Integration, String> {
    let i = get(db, id, None)?;
    if i.revision != revision {
        return Err(STALE.into());
    }
    Ok(i)
}
fn changed(db: &Connection, id: &str) -> Result<(), String> {
    db.execute("DELETE FROM permissions WHERE integration=?1", [id])
        .map_err(sql)?;
    advance(db)
}
fn advance(db: &Connection) -> Result<(), String> {
    db.execute("UPDATE local_profile SET policy=policy+1", [])
        .map_err(sql)?;
    Ok(())
}
impl Engine {
    pub(crate) fn list_integrations(
        &self,
        project: Option<&str>,
    ) -> Result<Vec<Integration>, String> {
        list(&*self.connection()?, project)
    }

    pub(crate) fn save_integration(&self, input: Edit) -> Result<Integration, String> {
        input.server.validate()?;
        let name = input.name.trim();
        let server = serde_json::to_string(&input.server).map_err(|_| DATABASE)?;
        if name.is_empty()
            || name.len() > 100
            || name.chars().any(char::is_control)
            || !safe(name)
            || !matches!(input.kind.as_str(), "mcp" | "search")
        {
            return Err("Enter a short, distinct integration name without credentials.".into());
        }
        if input.server.stdio() && (input.kind != "mcp" || !input.trusted) {
            return Err(
                "Trust this executable and its arguments before saving a local MCP server.".into(),
            );
        }
        let pin = input
            .server
            .stdio()
            .then(|| input.server.pin())
            .transpose()?;
        let key = input
            .key
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty());
        let _guard = self.accounts_lock.lock().map_err(|_| DATABASE)?;
        let old = match (&input.id, input.revision) {
            (Some(id), Some(rev)) => Some(current(&*self.connection()?, id, rev)?),
            (None, None) => None,
            _ => return Err(STALE.into()),
        };
        let id = input.id.unwrap_or_else(new_id);
        let previous = old.as_ref().and_then(|i| i.key_ref.as_deref());
        let moved = old.as_ref().is_some_and(|i| {
            i.server != input.server
                || i.kind != input.kind
                || pin.as_ref().is_some_and(|p| {
                    i.discovery
                        .as_ref()
                        .is_none_or(|old| old.launch != p.launch)
                })
        });
        let store = self.profile().keystore();
        let existing = previous
            .map(|r| accounts::read_key(store.as_ref(), r))
            .transpose();
        if (key.is_some() && input.clear_key)
            || key.is_some_and(|k| k.len() > 4096 || !k.bytes().all(|b| b.is_ascii_graphic()))
            || key
                .into_iter()
                .chain(existing.as_ref().ok().and_then(|v| v.as_deref()))
                .any(|k| {
                    name.contains(k)
                        || input.server.endpoint.contains(k)
                        || input
                            .server
                            .args
                            .iter()
                            .chain(input.server.env.keys())
                            .chain(input.server.env.values())
                            .chain(&input.server.secret_env)
                            .any(|v| v.contains(k))
                })
        {
            return Err("Put credentials only in the secret field. Use at most 4,096 characters without spaces.".into());
        }
        if previous.is_some() && moved && key.is_none() && !input.clear_key {
            return Err("Clear or replace the credential before changing the server.".into());
        }
        let retained = if !input.clear_key && key.is_none() {
            existing?
        } else {
            None
        };
        let active_key = key.or(retained.as_deref());
        input.server.check_key(active_key)?;
        let has_key = active_key.is_some();
        let discovery = pin
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| DATABASE)?;
        if input.kind == "search"
            && !has_key
            && input
                .server
                .endpoint
                .starts_with("https://api.search.brave.com/")
        {
            return Err("Enter the Brave Search subscription key.".into());
        }
        let commit = |reference: Option<&str>| {
            let mut db = self.connection()?;
            let tx = db.transaction().map_err(sql)?;
            let count = tx
                .execute(
                    "INSERT INTO integrations(id,name,kind,revision,server,key_ref,discovery)
            VALUES(?1,?2,?3,1,?4,?5,?7) ON CONFLICT(id) DO UPDATE SET
            name=excluded.name,kind=excluded.kind,revision=revision+1,server=excluded.server,
            key_ref=excluded.key_ref,discovery=excluded.discovery WHERE revision=?6",
                    params![
                        id,
                        name,
                        input.kind,
                        server,
                        reference,
                        input.revision,
                        discovery
                    ],
                )
                .map_err(|_| "Could not save. Use a distinct name and refresh Settings.")?;
            if count != 1 {
                return Err(STALE.into());
            }
            changed(&tx, &id)?;
            let result = get(&tx, &id, None)?;
            tx.commit().map_err(sql)?;
            Ok(result)
        };
        if key.is_some() || input.clear_key {
            accounts::replace_key(store.as_ref(), previous, key, !moved, commit)
        } else {
            commit(previous)
        }
    }

    pub(crate) fn remove_integration(&self, id: &str, revision: i64) -> Result<(), String> {
        let _guard = self.accounts_lock.lock().map_err(|_| DATABASE)?;
        let old = current(&*self.connection()?, id, revision)?;
        accounts::replace_key(
            self.profile().keystore().as_ref(),
            old.key_ref.as_deref(),
            None,
            false,
            |_| {
                let mut db = self.connection()?;
                let tx = db.transaction().map_err(sql)?;
                if tx
                    .execute(
                        "DELETE FROM integrations WHERE id=?1 AND revision=?2",
                        params![id, revision],
                    )
                    .map_err(sql)?
                    != 1
                {
                    return Err(STALE.into());
                }
                advance(&tx)?;
                tx.commit().map_err(sql)
            },
        )
    }

    pub(super) fn integration_key(&self, i: &Integration) -> Result<Option<String>, String> {
        let _guard = self.accounts_lock.lock().map_err(|_| DATABASE)?;
        current(&*self.connection()?, &i.id, i.revision)?;
        i.key_ref
            .as_deref()
            .map(|r| accounts::read_key(self.profile().keystore().as_ref(), r))
            .transpose()
    }
    pub(super) fn invalidate_discovery(&self, i: &Integration) -> Result<(), String> {
        let mut db = self.connection()?;
        let tx = db.transaction().map_err(sql)?;
        let retained = i
            .discovery
            .as_ref()
            .filter(|_| i.server.stdio())
            .map(|d| Discovery {
                launch: d.launch.clone(),
                protocol: String::new(),
                identity: String::new(),
                tools: vec![],
            })
            .map(|pin| serde_json::to_string(&pin))
            .transpose()
            .map_err(|_| DATABASE)?;
        if tx.execute("UPDATE integrations SET discovery=?3,revision=revision+1 WHERE id=?1 AND revision=?2",params![i.id,i.revision,retained]).map_err(sql)?==1{
            changed(&tx,&i.id)?;
        }
        tx.commit().map_err(sql)
    }
    pub(crate) fn stop_integration_test(&self, id: &str) -> Result<(), String> {
        self.active.stop(Some(&format!("test/{id}")))
    }

    pub(crate) async fn test_integration(
        &self,
        id: &str,
        revision: i64,
    ) -> Result<Integration, String> {
        let run = format!("test/{id}");
        let mut owner = self.active.enter(&run, None)?;
        let saved = current(&*self.connection()?, id, revision)?;
        let key = self.integration_key(&saved)?;
        if saved.kind == "search" {
            tokio::select! {biased;
                _=owner.cancel.wait_for(|v|*v)=>return Err("Connection test stopped.".into()),
                result=search::query(&saved.server.endpoint,key.as_deref(),"UAW connection test")=>result?,
            };
            return current(&*self.connection()?, id, revision);
        }
        let found = mcp::discover_pinned(
            &saved.server,
            key.as_deref(),
            owner.cancel.clone(),
            saved.discovery.as_ref(),
        )
        .await;
        if matches!(&found,Err(e) if e==mcp::STALE) {
            self.invalidate_discovery(&saved)?
        }
        let found = found?;
        for tool in &found.tools {
            if let Err(e) = schema::compile(&tool.schema) {
                self.invalidate_discovery(&saved)?;
                return Err(e);
            }
        }
        let mut db = self.connection()?;
        let tx = db.transaction().map_err(sql)?;
        let mut result = current(&tx, id, revision)?;
        if result.discovery.as_ref() != Some(&found) {
            tx.execute(
                "UPDATE integrations SET discovery=?2,revision=revision+1 WHERE id=?1",
                params![id, serde_json::to_string(&found).map_err(|_| DATABASE)?],
            )
            .map_err(sql)?;
            changed(&tx, id)?;
            result = get(&tx, id, None)?;
        }
        tx.commit().map_err(sql)?;
        Ok(result)
    }

    pub(crate) fn set_permission(&self, p: Permission) -> Result<(), String> {
        if p.permission == "preapproved" {
            let raw = p
                .arguments_text
                .as_ref()
                .filter(|s| s.len() <= 16384)
                .ok_or("Enter one JSON object up to 16 KiB.")?;
            let parsed = crate::strict_json::parse(raw.as_bytes())
                .map_err(|_| "Use JSON with unique object keys.")?;
            if p.arguments.as_ref() != Some(&parsed)
                || !parsed.is_object()
                || !super::safe_args(&parsed)
            {
                return Err(
                    "Use an exact JSON object without secrets or ambiguous numbers.".into(),
                );
            }
            let i = current(&*self.connection()?, &p.id, p.revision)?;
            if self
                .integration_key(&i)?
                .is_some_and(|key| super::echoes(&parsed, &key))
            {
                return Err("Keep the integration credential out of permission rules.".into());
            }
        }
        let mut db = self.connection()?;
        let tx = db.transaction().map_err(sql)?;
        let integration = current(&tx, &p.id, p.revision)?;
        let tool = integration
            .tools
            .iter()
            .find(|t| t.definition.name == p.name && t.definition.fingerprint == p.fingerprint)
            .ok_or(STALE)?;
        match p.permission.as_str() {
            "readOnly" if tool.definition.read_only => (),
            "ask" | "off" => (),
            "preapproved" => {
                let value = p.arguments.as_ref().ok_or(STALE)?;
                schema::validate(&tool.definition.schema, value)?;
            }
            _ => return Err("Only explicitly trusted inspection tools can run read-only.".into()),
        }
        let args = p
            .arguments
            .filter(|_| p.permission == "preapproved")
            .map(|v| v.to_string());
        tx.execute(
            "DELETE FROM permissions WHERE integration=?1 AND project IS ?2 AND name=?3",
            params![p.id, p.project_id, p.name],
        )
        .map_err(sql)?;
        if p.permission != "off" {
            tx.execute("INSERT INTO permissions(integration,project,name,fingerprint,mode,arguments) VALUES(?1,?2,?3,?4,?5,?6)",params![p.id,p.project_id,p.name,p.fingerprint,p.permission,args]).map_err(sql)?;
        }
        advance(&tx)?;
        tx.commit().map_err(sql)
    }
}
