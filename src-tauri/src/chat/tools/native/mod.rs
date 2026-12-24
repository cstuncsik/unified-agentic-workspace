//! Local tools have no ambient permission. The catalog binds a particular
//! checkout and its alternatives, each proposal binds the live Git snapshot.
mod commit;
mod files;
use super::{actions::Proposal, Call, Execution, Tool, DENIED};
use crate::{
    agents,
    chat::Transport,
    checkouts::{self, Checkout, Lease},
};
pub(crate) use files::export_text;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

const CHANGED: &str =
    "The checkout, index or proposed inputs changed. Review a new proposal before continuing.";
const BLOCKED: &str = "Coding is unavailable here. Check the project's permissions and attach an allowed checkout to a regular chat.";
const SENSITIVE: &str = "Sensitive or oversized content withheld. Review the files locally.";
const MAX: usize = 32768;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Selection {
    checkout: String,
    mode: Mode,
    alternate: Option<String>,
    agent: Option<String>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Mode {
    Inspect,
    Edit,
    Execute,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Roots {
    pub current: Checkout,
    pub alternate: Option<Checkout>,
}

fn permission(db: &Connection, chat: &str, c: &Checkout) -> Result<String, String> {
    db.query_row(
        "SELECT coalesce(p.coding,'ask') FROM conversations c
        LEFT JOIN projects p ON p.id=c.project_id
        LEFT JOIN checkouts base ON base.id=p.checkout_id
        WHERE c.id=?1 AND c.temporary=0 AND (p.checkout_id IS NULL OR base.repository=?2)",
        rusqlite::params![chat, c.repository],
        |r| r.get(0),
    )
    .map_err(|_| BLOCKED.into())
}
pub(crate) fn allow_agent(db: &Connection, chat: &str) -> Result<(), String> {
    let c = checkouts::selected(db, chat)?.ok_or(BLOCKED)?;
    if permission(db, chat, &c)? != "ask" {
        return Err(BLOCKED.into());
    }
    Ok(())
}
impl Selection {
    pub(super) fn agent(&self) -> Option<&str> {
        self.agent.as_deref()
    }
    pub(super) fn for_child(&self, current: &Checkout) -> Self {
        Self {
            checkout: current.id.clone(),
            mode: self.mode.clone(),
            alternate: None,
            agent: None,
        }
    }
    pub(super) fn external(&self) -> bool {
        self.agent.is_some() || self.mode == Mode::Execute
    }
    pub(super) fn resolve(
        &self,
        db: &Connection,
        chat: Option<&str>,
        delegate: bool,
    ) -> Result<Roots, String> {
        let chat = chat.ok_or(BLOCKED)?;
        let current = checkouts::selected(db, chat)?.ok_or(BLOCKED)?;
        let policy = permission(db, chat, &current)?;
        if self.checkout != current.id
            || !(policy == "ask"
                || (policy == "inspect" && self.mode == Mode::Inspect && self.agent.is_none()))
            || (!delegate && (self.alternate.is_some() || self.agent.is_some()))
            || self.agent.as_deref().is_some_and(|a| a != "custom")
        {
            return Err(BLOCKED.into());
        }
        let alternate = self
            .alternate
            .as_deref()
            .map(|id| checkouts::by_id(db, id))
            .transpose()?;
        if alternate
            .as_ref()
            .is_some_and(|a| a.repository != current.repository || current.id == a.id)
        {
            return Err(BLOCKED.into());
        }
        Ok(Roots { current, alternate })
    }

    pub(super) fn definitions(&self) -> Vec<Tool> {
        let path = json!({"type":"string","minLength":1,"maxLength":512});
        let string = json!({"type":"string"});
        let mut tools = vec![];
        let mut add = |name: &str, description: &str, properties: Value| {
            let required: Vec<_> = properties.as_object().unwrap().keys().collect();
            tools.push(Tool{name:name.into(),description:description.into(),
                schema:json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})});
        };
        add(
            "read_file",
            "Read one UTF-8 file relative to the selected checkout.",
            json!({"path":path}),
        );
        add(
            "git_diff",
            "Inspect tracked changes against HEAD in this checkout.",
            json!({}),
        );
        if self.mode != Mode::Inspect {
            add("patch_file","Replace exactly one matching text block. Empty before creates a new file in an existing directory.",json!({"path":path,"before":string,"after":string}));
            add("git_commit","Commit only these unstaged UTF-8 file changes in this checkout. No deletions or hooks.",json!({"paths":{"type":"array","uniqueItems":true,"items":path,"minItems":1,"maxItems":12},"message":{"type":"string","minLength":1,"maxLength":500}}));
        }
        if self.mode == Mode::Execute {
            for (name, label) in [("run_command", "command"), ("run_tests", "test command")] {
                add(name,&format!("Request one {label} as an absolute executable and literal arguments at the checkout root. Runs with OS privileges."),
                    json!({"program":path,"args":{"type":"array","items":string,"maxItems":100}}));
            }
        }
        tools
    }
}

pub(super) fn handles(name: &str) -> bool {
    matches!(
        name,
        "read_file" | "git_diff" | "patch_file" | "git_commit" | "run_command" | "run_tests"
    )
}

// This material stays in the local review. Only the original model arguments
// and the authorized result are portable across destinations.
#[derive(PartialEq)]
struct Preview {
    label: &'static str,
    detail: Value,
    fingerprint: String,
    operation: Operation,
}
#[derive(PartialEq)]
enum Operation {
    Inspect(String),
    Patch(files::Change),
    Commit(commit::Commit),
    Process(String, Vec<String>),
}
fn inspect(c: &Checkout, call: &Call) -> Result<Preview, String> {
    let a = &call.arguments;
    let path = a["path"].as_str().unwrap_or_default();
    let fingerprint = checkouts::snapshot(c)?;
    let (label, detail, operation) = match call.name.as_str() {
        "read_file" | "git_diff" => {
            let (label, output) = if call.name == "read_file" {
                (
                    "Read file",
                    files::read(c, path)?
                        .ok_or("Choose an existing file.")?
                        .text,
                )
            } else {
                (
                    "Inspect diff",
                    checkouts::git(
                        c,
                        &[
                            "diff",
                            "--no-ext-diff",
                            "--no-textconv",
                            "--no-color",
                            "HEAD",
                            "--",
                        ],
                    )?,
                )
            };
            (label, json!({"preview":output}), Operation::Inspect(output))
        }
        "patch_file" => {
            let change = files::change(
                c,
                path,
                a["before"].as_str().ok_or(DENIED)?,
                a["after"].as_str().ok_or(DENIED)?,
            )?;
            (
                "Apply patch",
                json!({"changes":[change]}),
                Operation::Patch(change),
            )
        }
        "git_commit" => {
            let commit = commit::review(c, a)?;
            ("Commit changes", json!(commit), Operation::Commit(commit))
        }
        "run_command" | "run_tests" => {
            let program = a["program"].as_str().ok_or(DENIED)?;
            let args: Vec<String> =
                serde_json::from_value(a["args"].clone()).map_err(|_| DENIED)?;
            let file = Path::new(program);
            let err = "Use an absolute path to a regular executable with literal arguments.";
            if !file.is_absolute() || !file.is_file() || args.iter().any(|s| s.contains('\0')) {
                return Err(err.into());
            }
            let exe = file.canonicalize().map_err(|_| err)?;
            #[cfg(windows)]
            if !exe
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("exe"))
            {
                return Err(err.into());
            }
            let root = Path::new(&c.path);
            let mut hash = Sha256::new();
            let mut paths = vec![];
            for arg in &args {
                let value = arg
                    .strip_prefix("--")
                    .and_then(|a| a.split_once('='))
                    .map_or(arg.as_str(), |(_, v)| v);
                if value.is_empty() {
                    continue;
                }
                let relative = Path::new(value);
                let path = root.join(relative);
                if relative
                    .components()
                    .any(|c| matches!(c, std::path::Component::ParentDir))
                    || (relative.is_absolute() && !path.starts_with(root))
                {
                    return Err("Use file arguments inside the selected checkout.".into());
                }
                if path
                    .components()
                    .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
                {
                    return Err("Git metadata is not an allowed file argument.".into());
                }
                let ancestor = path
                    .ancestors()
                    .find(|p| p.exists() || p.is_symlink())
                    .ok_or(err)?;
                if ancestor.canonicalize().map_err(|_| err)? != ancestor {
                    return Err("File arguments cannot traverse symbolic links.".into());
                }
                if path.is_symlink() || path.exists() {
                    let canonical = path.canonicalize().map_err(|_| err)?;
                    if !canonical.starts_with(root)
                        || canonical != path
                        || canonical.starts_with(root.join(".git"))
                    {
                        return Err("Use unlinked file arguments within the checkout.".into());
                    }
                    if canonical.is_file() {
                        paths.push(value.to_owned());
                    }
                }
            }
            // Rebuilt under the lease. Includes newly appearing arguments
            // and ignored scripts that are invisible in Git status.
            crate::mcp::hash_launch(&mut hash, program, &paths, root).map_err(|_| {
                "Cannot verify this executable and its file arguments (512 MiB total)."
            })?;
            let label = if call.name == "run_tests" {
                "Run tests"
            } else {
                "Run command"
            };
            let exe = exe.to_str().ok_or(err)?.to_owned();
            (
                label,
                json!({"executable":exe,"sha256":format!("{:x}",hash.finalize())}),
                Operation::Process(exe, args),
            )
        }
        _ => return Err(DENIED.into()),
    };
    if detail.to_string().len() > MAX * 2 || !super::safe_args(&detail) {
        return Err(SENSITIVE.into());
    }
    Ok(Preview {
        label,
        detail,
        fingerprint,
        operation,
    })
}

async fn preview(c: &Checkout, call: &Call) -> Result<Preview, String> {
    let (c, call) = (c.clone(), call.clone());
    tokio::task::spawn_blocking(move || inspect(&c, &call))
        .await
        .map_err(|_| CHANGED)?
}

// A dropped future cannot prove that its descendants exited.
pub(in crate::chat) struct ProcessLease(pub Option<Lease>);
impl Drop for ProcessLease {
    fn drop(&mut self) {
        if let Some(lease) = self.0.as_ref() {
            lease.quarantine()
        }
    }
}

impl<T: Transport> Execution<'_, T> {
    // A policy edit must also wake a quiet process. Await its cleanup before
    // returning to the lease guard, even when this run has been stopped.
    pub(super) async fn supervise<F: std::future::Future>(&self, job: F) -> F::Output {
        tokio::pin!(job);
        loop {
            tokio::select! {
                result=&mut job=>return result,
                _=tokio::time::sleep(std::time::Duration::from_millis(150))=>{
                    let allowed=self.engine.connection().and_then(|db|{
                        self.catalog.as_ref().ok_or(DENIED)?.check(&db,&self.chat)
                    });
                    if allowed.is_err(){
                        let _=self.engine.stop_chat(&self.run);
                        return job.await
                    }
                }
            }
        }
    }

    pub(super) async fn writer(&self, c: &Checkout) -> Result<Lease, String> {
        let (profile, target, cancel) = (
            self.engine.profile().clone(),
            c.clone(),
            self.cancel.clone(),
        );
        let (notify, mut waiting) = tokio::sync::oneshot::channel();
        let mut job = tokio::task::spawn_blocking(move || {
            checkouts::acquire(
                &profile,
                &target,
                || *cancel.borrow() || cancel.has_changed().is_err(),
                || {
                    let _ = notify.send(());
                },
            )
        });
        let result = tokio::select! {
            r=&mut job=>r,
            Ok(())=&mut waiting=>{ self.activity("writer")?; job.await }
        };
        result.map_err(|_| "Checkout coordination failed. Check ownership before retrying.")?
    }

    pub(super) async fn native(&self, call: &Call) -> Result<String, String> {
        let c = &self
            .catalog
            .as_ref()
            .and_then(|x| x.roots.as_ref())
            .ok_or(DENIED)?
            .current;
        self.check()?;
        let plan = match preview(c, call).await {
            Ok(p) => p,
            Err(message) => return self.blocked(call, &message).await,
        };
        let mut p = self.proposal(call)?;
        p.label = plan.label.into();
        p.destination = format!("{} · {}", c.branch.as_deref().unwrap_or("Detached"), c.path);
        p.arguments =
            json!({"request":call.arguments,"review":plan.detail,"snapshot":plan.fingerprint});
        p.scope=match plan.operation {
            Operation::Process(..)=>"Runs as you · Can change files outside this checkout, use credentials and access the network",
            Operation::Inspect(_)=>"Read only · Share this content once",
            _=>"Ask once · Only the changes below"
        }.into();
        p.can_approve = true;
        if !self.permit(&mut p, false).await? {
            return Ok("Denied.".into());
        }
        let result = self.apply_native(&p, c, call, plan).await;
        match result {
            Ok((status, output)) => {
                let text = if output.len() <= MAX && super::safe(&output) {
                    output
                } else {
                    SENSITIVE.into()
                };
                self.finish(&p, status, &text, &[])?;
                if status == "uncertain" {
                    return Err(text);
                }
                Ok(text)
            }
            Err(error) => {
                self.finish(
                    &p,
                    if *self.cancel.borrow() {
                        "stopped"
                    } else {
                        "failed"
                    },
                    &error,
                    &[],
                )?;
                Err(error)
            }
        }
    }

    async fn apply_native(
        &self,
        p: &Proposal,
        c: &Checkout,
        call: &Call,
        plan: Preview,
    ) -> Result<(&'static str, String), String> {
        let lease = if matches!(plan.operation, Operation::Inspect(_)) {
            None
        } else {
            Some(self.writer(c).await?)
        };
        let _slot = self
            .share
            .as_ref()
            .ok_or(DENIED)?
            .slot(self.cancel.clone())
            .await?;
        self.check()?;
        if preview(c, call).await? != plan {
            return Err(CHANGED.into());
        }
        self.claim(p)?;
        match plan.operation {
            Operation::Inspect(text) => Ok(("completed", text)),
            Operation::Patch(change) => {
                files::apply(c, &change, || self.check())?;
                Ok(("completed", format!("Updated {}", change.path)))
            }
            Operation::Commit(commit) => {
                // Never block a runtime thread on Git or let a cancelled
                // future drop its lease while Git is still writing.
                let db = self.engine.db.clone();
                let catalog = self.catalog.clone().ok_or(DENIED)?;
                let share = self.share.clone().ok_or(DENIED)?;
                let chat = self.chat.clone();
                let cancel = self.cancel.clone();
                let target = c.clone();
                let worker_run = self.engine.headless().then(|| self.run.clone());
                let id = tokio::task::spawn_blocking(move || {
                    let _lease = lease;
                    commit::apply(&target, &commit, &plan.fingerprint, || {
                        let db = db.lock().map_err(|_| super::DATABASE)?;
                        if *cancel.borrow() || cancel.has_changed().is_err() || !share.live() {
                            return Err("Stopped.".into());
                        }
                        if let Some(id) = &worker_run {
                            crate::chat::scheduled::check(&db, id)?;
                        }
                        catalog.check(&db, &chat)
                    })
                })
                .await
                .map_err(|_| "Commit interrupted. Inspect Git before continuing.")??;
                Ok(("completed", format!("Committed {id}")))
            }
            Operation::Process(exe, args) => {
                let mut guard = ProcessLease(lease);
                let outcome = self
                    .supervise(agents::command(
                        &exe,
                        &args,
                        &c.path,
                        self.cancel.clone(),
                        |_| {},
                    ))
                    .await;
                if outcome.uncertain {
                    return Ok(("uncertain","Process cleanup unconfirmed. Verify the checkout before recovering ownership.".into()));
                }
                guard.0.take();
                let status = if *self.cancel.borrow() {
                    "stopped"
                } else if outcome.success {
                    "completed"
                } else {
                    "failed"
                };
                let result = if outcome.success {
                    "Process succeeded."
                } else if status == "stopped" {
                    "Process stopped."
                } else {
                    "Process failed."
                };
                let exit = outcome
                    .exit_code
                    .map(|code| format!(" Exit code {code}."))
                    .unwrap_or_default();
                Ok((status, format!("{result}{exit}\n{}", outcome.text)))
            }
        }
    }
}
