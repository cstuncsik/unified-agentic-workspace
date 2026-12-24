//! Unattended grants are scoped to one version of the schedule. Never infer
//! authority from an interactive decision or from a tool's self-description.
use super::{actions::Proposal, sql, Execution, DENIED, STALE};
use crate::{
    automation::{self, Mode, Plan},
    chat::{scheduled, store, Transport},
};
use rusqlite::{params, Connection, OptionalExtension};

pub(super) fn plan(db: &Connection, run: &str) -> Result<Plan, String> {
    let raw: String = db
        .query_row(
            "SELECT s.plan FROM runs r JOIN occurrences o ON o.id=r.occurrence
        JOIN schedules s ON s.id=o.schedule_id AND s.version=o.version
        WHERE r.id=?1 AND s.consent=o.version AND o.status='running' AND o.stop_requested=0",
            [run],
            |r| r.get(0),
        )
        .map_err(|_| STALE)?;
    automation::decode(&raw)
}

fn matches_rule(grant: &Plan, p: &Proposal) -> bool {
    let input = if super::native::handles(&p.name) || p.name == "delegate" {
        &p.arguments["request"]
    } else {
        &p.arguments
    };
    grant.rules.iter().any(|rule| {
        rule.tool == p.name
            && crate::strict_json::parse(rule.arguments_text.as_bytes())
                .is_ok_and(|args| &args == input)
    })
}

fn allowed(grant: &Plan, p: &Proposal, automatic: bool) -> Result<bool, String> {
    if !p.can_approve {
        return Err(DENIED.into());
    }
    match grant.mode {
        Mode::ReadOnly => {
            if matches!(p.name.as_str(), "web_search" | "read_file" | "git_diff")
                || (p.name.starts_with("mcp_") && automatic)
            {
                Ok(true)
            } else {
                Err(DENIED.into())
            }
        }
        Mode::Ask => Ok(false),
        Mode::Preapproved => {
            Ok(matches_rule(grant, p) && (!p.name.starts_with("mcp_") || automatic))
        }
        Mode::Unrestricted => Ok(true),
    }
}

impl<T: Transport> Execution<'_, T> {
    pub(super) fn scheduled_permit(
        &self,
        p: &mut Proposal,
        automatic: bool,
    ) -> Result<bool, String> {
        let mut db = self.engine.connection()?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql)?;
        scheduled::check(&tx, &self.run)?;
        let grant = plan(&tx, &self.run)?;
        let auto = allowed(&grant, p, automatic)?;
        let label = match grant.mode {
            Mode::ReadOnly => "Read-only · Reviewed inspection",
            Mode::Ask => "Ask · Review once",
            Mode::Preapproved if auto => "Preapproved · Exact rule",
            Mode::Preapproved => "Preapproved · Exception, review once",
            Mode::Unrestricted => "Unrestricted · Unattended",
        };
        p.scope = if p.name == "web_search" || p.name.starts_with("mcp_") {
            label.to_owned()
        } else {
            format!("{label} · {}", p.scope.trim_start_matches("Ask once · "))
        };
        let previous:Option<(String,Option<String>)>=tx.query_row(
            "SELECT proposal,decision FROM actions WHERE id=?1 AND run_id=?2 AND status='approval'",
            params![p.id,self.run],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
        let proposal = store::json(p).map_err(sql)?;
        if let Some((old, decision)) = previous {
            // Rebuilt using live checkout snapshot, endpoint, definition,
            // arguments, identity, project and resource before every resume.
            if old != proposal {
                return Err(STALE.into());
            }
            tx.commit().map_err(sql)?;
            drop(db);
            return match decision.as_deref() {
                Some("approve") => Ok(true),
                Some("deny") => {
                    self.finish(p, "denied", "Denied. No action was taken.", &[])?;
                    Ok(false)
                }
                _ => Err(STALE.into()),
            };
        }
        tx.execute("INSERT INTO actions(id,run_id,proposal,status,decision) VALUES(?1,?2,?3,'approval',?4)",
            params![p.id,self.run,proposal,auto.then_some("rule")]).map_err(sql)?;
        store::event(&tx, &self.run, if auto { "rule" } else { "approval" }).map_err(sql)?;
        if !auto {
            tx.execute(
                "UPDATE runs SET activity='approval' WHERE id=?1",
                [&self.run],
            )
            .map_err(sql)?;
        }
        tx.commit().map_err(sql)?;
        if auto {
            Ok(true)
        } else {
            Err(scheduled::PAUSED.into())
        }
    }
}

// Resolve only identities used by a preapproval, outside the write
// transaction. Rebuilding the grant under the lock pins the same policy.
impl crate::engine::Engine {
    pub(crate) fn check_rule_secrets(&self, p: &Plan) -> Result<(), String> {
        if p.rules.is_empty() {
            return Ok(());
        }
        let project = p
            .chat_id
            .as_deref()
            .map(|id| {
                self.connection()?
                    .query_row(
                        "SELECT project_id FROM conversations WHERE id=?1",
                        [id],
                        |r| r.get::<_, Option<String>>(0),
                    )
                    .map_err(sql)
            })
            .transpose()?
            .flatten();
        let calls = p
            .rules
            .iter()
            .map(|rule| {
                Ok(super::Call {
                    name: rule.tool.clone(),
                    arguments: crate::strict_json::parse(rule.arguments_text.as_bytes())
                        .map_err(|_| STALE)?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        self.check_call_secrets(project.as_deref(), p.tools.search_id.as_deref(), &calls)
    }

    // A pending batch outlives the worker. Check every integration in the
    // batch before persisting the first approval, including later calls.
    pub(super) fn check_call_secrets(
        &self,
        project: Option<&str>,
        search: Option<&str>,
        calls: &[super::Call],
    ) -> Result<(), String> {
        let integrations = super::config::list(&*self.connection()?, project)?;
        for integration in integrations {
            let targets = |c: &&super::Call| {
                (c.name == "web_search" && search == Some(integration.id.as_str()))
                    || integration
                        .tools
                        .iter()
                        .any(|t| super::namespace(&integration.id, &t.definition.name) == c.name)
            };
            let mut relevant = calls.iter().filter(targets).peekable();
            if relevant.peek().is_some() {
                if let Some(key) = self.integration_key(&integration)? {
                    if relevant.any(|c| super::echoes(&c.arguments, &key)) {
                        return Err(
                            "The proposed arguments contain an integration credential.".into()
                        );
                    }
                }
            }
        }
        Ok(())
    }
}
