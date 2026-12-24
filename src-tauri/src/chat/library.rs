//! Local library and membership. Navigation links are never an access check.
//! Both the inspector and execution resolve the chat's current scope here.
use super::{files, Engine, DATABASE};
use crate::util::{new_id, now_rfc3339};
use rusqlite::{params, Connection, Result as SqlResult};
use serde::Serialize;

#[derive(Serialize)]
struct ProjectName {
    id: String,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Project {
    pub id: String,
    pub name: String,
    pub instructions: String,
    pub memory_enabled: bool,
    pub revision: i64,
}

#[derive(Serialize)]
struct Prompt {
    id: String,
    name: String,
    body: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Memory {
    pub id: String,
    pub project_id: Option<String>,
    pub body: String,
    pub provenance: String,
    pub revision: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    projects: Vec<ProjectName>,
    project: Option<Project>,
    personal_enabled: bool,
    prompts: Vec<Prompt>,
    memories: Vec<Memory>,
    files: Vec<files::Source>,
}

pub(super) struct Scope {
    pub project: Option<Project>,
    pub temporary: bool,
    pub personal_enabled: bool,
    pub membership_revision: i64,
    pub memory_revision: i64,
}

impl Scope {
    pub fn read(db: &Connection, chat: Option<&str>, sheet: Option<&str>) -> SqlResult<Self> {
        let (project_id, temporary, membership_revision): (Option<String>, bool, i64) = match chat {
            Some(id) => db.query_row(
                "SELECT project_id,temporary,scope_revision FROM conversations WHERE id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?,
            None => (sheet.map(str::to_owned), false, 0),
        };
        let project =
            project_id
                .map(|id| {
                    db.query_row(
            "SELECT name,instructions,memory_enabled,revision FROM projects WHERE id=?1",
            [&id], |r| Ok(Project {
                id:id.clone(), name:r.get(0)?, instructions:r.get(1)?,
                memory_enabled:!temporary && r.get(2)?, revision:r.get(3)?,
            }),
        )
                })
                .transpose()?;
        let (personal_enabled, memory_revision) = if temporary {
            (false, 0)
        } else {
            db.query_row(
                "SELECT personal_enabled,memory_revision FROM local_profile",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
        };
        Ok(Self {
            project,
            temporary,
            personal_enabled,
            membership_revision,
            memory_revision,
        })
    }

    pub fn project_id(&self) -> Option<&str> {
        self.project.as_ref().map(|p| p.id.as_str())
    }

    fn enabled(&self, project: Option<&str>) -> bool {
        if project.is_none() {
            self.personal_enabled
        } else {
            self.project.as_ref().is_some_and(|p| p.memory_enabled)
        }
    }

    // Disabled entries remain editable/deletable in the user's library.
    // A temporary chat cannot even enumerate them.
    pub fn memories(&self, db: &Connection, managing: bool) -> SqlResult<Vec<Memory>> {
        if self.temporary {
            return Ok(Vec::new());
        }
        let mut query = db.prepare(
            "SELECT id,project_id,body,provenance,revision FROM memories
             WHERE (project_id IS NULL AND ?1) OR (project_id=?2 AND ?3) ORDER BY rowid",
        )?;
        let rows = query.query_map(
            params![
                managing || self.personal_enabled,
                self.project_id(),
                managing || self.enabled(self.project_id())
            ],
            |r| {
                Ok(Memory {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    body: r.get(2)?,
                    provenance: r.get(3)?,
                    revision: r.get(4)?,
                })
            },
        )?;
        rows.collect()
    }

    fn check(db: &Connection, chat: Option<&str>, project: Option<&str>) -> Result<Self, String> {
        let scope = Self::read(db, chat, None).map_err(|_| DATABASE)?;
        if scope.temporary {
            return Err("Memory is unavailable in temporary chats.".into());
        }
        if project.is_some() && project != scope.project_id() {
            return Err("Open a chat in this project to manage its memory.".into());
        }
        Ok(scope)
    }
}

fn name(input: &str) -> Result<String, String> {
    let name = input.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > 120 {
        return Err("Enter a name between 1 and 120 characters.".into());
    }
    Ok(name)
}

fn changed(result: SqlResult<usize>) -> Result<(), String> {
    match result {
        Ok(1) => Ok(()),
        Ok(_) => Err("This item is no longer available here.".into()),
        Err(_) => Err(DATABASE.into()),
    }
}

fn read_library(db: &Connection, chat: Option<&str>, sheet: Option<&str>) -> SqlResult<Library> {
    if chat.is_some() && sheet.is_some() {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let scope = Scope::read(db, chat, sheet)?;
    let files = files::list(db, chat, scope.project_id())?;
    // The project editor only needs this project's instructions and files.
    if sheet.is_some() {
        return Ok(Library {
            project: scope.project,
            files,
            projects: Vec::new(),
            prompts: Vec::new(),
            memories: Vec::new(),
            personal_enabled: false,
        });
    }
    let projects = db
        .prepare("SELECT id,name FROM projects ORDER BY name COLLATE NOCASE,id")?
        .query_map([], |r| {
            Ok(ProjectName {
                id: r.get(0)?,
                name: r.get(1)?,
            })
        })?
        .collect::<SqlResult<_>>()?;
    let prompts = db
        .prepare("SELECT id,name,body FROM prompts ORDER BY name COLLATE NOCASE,id")?
        .query_map([], |r| {
            Ok(Prompt {
                id: r.get(0)?,
                name: r.get(1)?,
                body: r.get(2)?,
            })
        })?
        .collect::<SqlResult<_>>()?;
    Ok(Library {
        projects,
        prompts,
        personal_enabled: scope.personal_enabled,
        files,
        memories: scope.memories(db, true)?,
        project: scope.project,
    })
}

impl Engine {
    pub fn library(&self, chat: Option<&str>, sheet: Option<&str>) -> Result<Library, String> {
        read_library(&*self.connection()?, chat, sheet).map_err(|_| DATABASE.into())
    }

    pub fn save_project(
        &self,
        id: Option<String>,
        title: &str,
        instructions: &str,
    ) -> Result<String, String> {
        let name = name(title)?;
        if instructions.len() > 32 * 1024 {
            return Err("Keep project instructions within 32 KiB.".into());
        }
        let db = self.connection()?;
        if let Some(id) = id {
            changed(db.execute(
                "UPDATE projects SET name=?2,instructions=?3,revision=revision+1 WHERE id=?1",
                params![id, name, instructions],
            ))?;
            return Ok(id);
        }
        let id = new_id();
        changed(db.execute(
            "INSERT INTO projects(id,name,instructions) VALUES(?1,?2,?3)",
            params![id, name, instructions],
        ))?;
        Ok(id)
    }

    pub fn remove_project(&self, id: &str) -> Result<(), String> {
        // FK actions detach chats and remove shared data in the same statement.
        changed(
            self.connection()?
                .execute("DELETE FROM projects WHERE id=?1", [id]),
        )
    }

    pub fn create_chat(
        &self,
        project: Option<&str>,
        temporary: bool,
        adopt_draft: bool,
    ) -> Result<String, String> {
        let mut db = self.connection()?;
        let tx = db.transaction().map_err(|_| DATABASE)?;
        let id = new_id();
        changed(tx.execute(
            "INSERT INTO conversations(id,updated_at,project_id,temporary,draft,draft_selection,checkout_id)
             SELECT ?1,?2,?3,?4,iif(?5,new_draft,''),iif(?5,new_draft_selection,''),
                    CASE WHEN NOT ?4 THEN (SELECT checkout_id FROM projects WHERE id=?3) END FROM local_profile",
            params![id,now_rfc3339(),project,temporary,adopt_draft]))?;
        if adopt_draft {
            changed(tx.execute(
                "UPDATE local_profile SET new_draft='',new_draft_selection=''",
                [],
            ))?;
        }
        tx.commit().map_err(|_| DATABASE)?;
        Ok(id)
    }

    pub fn move_chat(&self, id: &str, project: Option<&str>) -> Result<(), String> {
        changed(self.connection()?.execute(
            "UPDATE conversations SET project_id=?2 WHERE id=?1",
            params![id, project],
        ))
    }

    pub fn save_prompt(
        &self,
        id: Option<String>,
        title: &str,
        body: &str,
    ) -> Result<String, String> {
        let name = name(title)?;
        if body.trim().is_empty() || body.len() > 128 * 1024 {
            return Err("Enter a prompt up to 128 KiB.".into());
        }
        let db = self.connection()?;
        if let Some(id) = id {
            changed(db.execute(
                "UPDATE prompts SET name=?2,body=?3 WHERE id=?1",
                params![id, name, body],
            ))?;
            return Ok(id);
        }
        let id = new_id();
        changed(db.execute(
            "INSERT INTO prompts(id,name,body) VALUES(?1,?2,?3)",
            params![id, name, body],
        ))?;
        Ok(id)
    }

    pub fn remove_prompt(&self, id: &str) -> Result<(), String> {
        changed(
            self.connection()?
                .execute("DELETE FROM prompts WHERE id=?1", [id]),
        )
    }

    pub fn set_memory(
        &self,
        chat: Option<&str>,
        project: Option<&str>,
        enabled: bool,
    ) -> Result<(), String> {
        let db = self.connection()?;
        Scope::check(&db, chat, project)?;
        changed(match project {
            Some(id) => db.execute(
                "UPDATE projects SET memory_enabled=?2,revision=revision+1 WHERE id=?1",
                params![id, enabled],
            ),
            None => db.execute(
                "UPDATE local_profile SET personal_enabled=?1,memory_revision=memory_revision+1",
                [enabled],
            ),
        })
    }

    pub fn save_memory(
        &self,
        chat: Option<&str>,
        project: Option<&str>,
        id: Option<String>,
        body: &str,
        run: Option<&str>,
    ) -> Result<String, String> {
        let db = self.connection()?;
        let scope = Scope::check(&db, chat, project)?;
        let body = body.trim();
        if body.is_empty() || body.len() > 8192 {
            return Err("Enter a memory up to 8 KiB.".into());
        }
        if let Some(id) = id {
            changed(db.execute(
                "UPDATE memories SET body=?3,revision=revision+1 WHERE id=?1 AND project_id IS ?2",
                params![id, project, body],
            ))?;
            return Ok(id);
        }
        if !scope.enabled(project) {
            return Err("Enable memory for this scope first.".into());
        }
        // Never auto-save model output. A proposal is ordinary, editable UI
        // state until the user saves it. Record public attribution only.
        let provenance: String = match run {
            Some(run) => db
                .query_row(
                    "SELECT 'From '||json_extract(destination,'$.model')||' · '||created_at
                 FROM runs WHERE id=?1 AND conversation_id=?2 AND status='completed'",
                    params![run, chat],
                    |r| r.get(0),
                )
                .map_err(|_| "Choose a finished reply in this chat.")?,
            None => "Added by you".into(),
        };
        let id = new_id();
        changed(db.execute(
            "INSERT INTO memories(id,project_id,body,provenance) VALUES(?1,?2,?3,?4)",
            params![id, project, body, provenance],
        ))?;
        Ok(id)
    }

    pub fn remove_memory(
        &self,
        chat: Option<&str>,
        project: Option<&str>,
        id: &str,
    ) -> Result<(), String> {
        let db = self.connection()?;
        Scope::check(&db, chat, project)?;
        changed(db.execute(
            "DELETE FROM memories WHERE id=?1 AND project_id IS ?2",
            params![id, project],
        ))
    }
}
