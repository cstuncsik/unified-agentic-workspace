use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, TransactionBehavior};

use crate::util::now_rfc3339;

type Migration = (i64, &'static str, &'static str);
const CHAT_MIGRATIONS: &[Migration] = &[
    (
        1,
        "local_profile",
        include_str!("chat/0001_local_profile.sql"),
    ),
    (2, "accounts", include_str!("chat/0002_accounts.sql")),
    (3, "chat", include_str!("chat/0003_chat.sql")),
    (4, "history", include_str!("chat/0004_history.sql")),
    (5, "library", include_str!("chat/0005_library.sql")),
    (6, "files", include_str!("chat/0006_files.sql")),
    (7, "tools", include_str!("chat/0007_tools.sql")),
    (8, "checkouts", include_str!("chat/0008_checkouts.sql")),
    (9, "github", include_str!("chat/0009_github.sql")),
    (10, "coding", include_str!("chat/0010_coding.sql")),
    (11, "artifacts", include_str!("chat/0011_artifacts.sql")),
    (12, "automations", include_str!("chat/0012_automations.sql")),
];

pub fn open(path: &Path) -> Result<Connection, Box<dyn std::error::Error>> {
    let flags = OpenFlags::default() | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let mut conn = Connection::open_with_flags(path, flags)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", true)?;
    migrate(&mut conn, CHAT_MIGRATIONS)?;
    let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    if mode != "wal" {
        return Err("SQLite WAL is unavailable for the profile".into());
    }
    Ok(conn)
}

/// Take the write lock before inspecting the migration history. Two first
/// launches must never decide to apply the same migration independently.
fn migrate(conn: &mut Connection, series: &[Migration]) -> Result<(), Box<dyn std::error::Error>> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version    INTEGER PRIMARY KEY NOT NULL,
            name       TEXT NOT NULL,
            applied_at TEXT NOT NULL
        );",
    )?;

    // Fail closed on another series, gaps, or a schema written by a newer build.
    let mut applied = 0;
    {
        let mut stmt =
            tx.prepare("SELECT version, name FROM schema_migrations ORDER BY version")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let version: i64 = row.get(0)?;
            let name: String = row.get(1)?;
            if !matches!(series.get(applied), Some((v, n, _)) if *v == version && *n == name) {
                return Err("incompatible SQLite migration history".into());
            }
            applied += 1;
        }
    }
    for (version, name, sql) in &series[applied..] {
        tx.execute_batch(sql)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            rusqlite::params![version, name, now_rfc3339()],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// The 0.1 schema is available only for the legacy regression fixtures.
#[cfg(test)]
pub(crate) fn run_migrations(conn: &mut Connection) -> Result<(), Box<dyn std::error::Error>> {
    migrate(conn, LEGACY_MIGRATIONS)
}

#[cfg(test)]
const LEGACY_MIGRATIONS: &[Migration] = &[
    (
        1,
        "init_workspaces",
        include_str!("migrations/0001_init.sql"),
    ),
    (
        2,
        "projects_sessions",
        include_str!("migrations/0002_projects_sessions.sql"),
    ),
    (
        3,
        "repository_sources",
        include_str!("migrations/0003_repository_sources.sql"),
    ),
    (
        4,
        "coding_workspaces",
        include_str!("migrations/0004_coding_workspaces.sql"),
    ),
    (5, "reviews", include_str!("migrations/0005_reviews.sql")),
    (6, "events", include_str!("migrations/0006_events.sql")),
    (
        7,
        "agent_sessions",
        include_str!("migrations/0007_agent_sessions.sql"),
    ),
    (
        8,
        "artifacts",
        include_str!("migrations/0008_artifacts.sql"),
    ),
    (
        9,
        "session_artifact_link",
        include_str!("migrations/0009_session_artifact_link.sql"),
    ),
    (
        10,
        "provider_accounts",
        include_str!("migrations/0010_provider_accounts.sql"),
    ),
    (
        11,
        "agent_session_account",
        include_str!("migrations/0011_agent_session_account.sql"),
    ),
    (
        12,
        "agent_session_kind",
        include_str!("migrations/0012_agent_session_kind.sql"),
    ),
    (
        13,
        "agent_session_mode",
        include_str!("migrations/0013_agent_session_mode.sql"),
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn has_table(db: &Connection, name: &str) -> bool {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",
            [name],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn two_connections_share_one_chat_schema_with_wal_and_foreign_keys() {
        let dir = tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap().join("chat.sqlite");
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let launch = || {
                barrier.wait();
                open(&path).unwrap()
            };
            let other = scope.spawn(launch);
            let first = launch();
            let second = other.join().unwrap();
            for db in [&first, &second] {
                let mode: String = db
                    .query_row("PRAGMA journal_mode", [], |row| row.get(0))
                    .unwrap();
                assert_eq!(mode, "wal");
                let fk: bool = db
                    .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
                    .unwrap();
                assert!(fk);
                let migrations: i64 = db
                    .query_row("SELECT count(*) FROM schema_migrations", [], |r| r.get(0))
                    .unwrap();
                assert_eq!(migrations as usize, CHAT_MIGRATIONS.len());
                assert!(has_table(db, "local_profile"));
                assert!(!has_table(db, "workspaces"));
            }
        });
    }

    #[test]
    fn populated_v03_profile_preserves_selected_path_alternatives_and_provider() {
        upgrade_populated_profile(3);
    }

    #[test]
    fn populated_v04_profile_upgrades_with_nested_fork_drafts_usage_and_exclusions() {
        upgrade_populated_profile(4);
    }

    #[test]
    fn populated_v05_profile_preserves_history_library_citations_and_scope_without_grants() {
        upgrade_populated_profile(6);
    }

    #[test]
    fn populated_v06_preserves_grants_forks_limits_and_does_not_repeat_actions() {
        upgrade_active_profile(7);
    }

    #[test]
    fn populated_v07_keeps_worktrees_pull_requests_policy_and_history_without_artifacts() {
        upgrade_active_profile(10);
    }

    #[test]
    fn populated_v08_keeps_artifact_and_draft_without_granting_worker_access() {
        upgrade_active_profile(11);
    }

    fn upgrade_active_profile(schema: usize) {
        use crate::engine::{Engine, Profile};
        use serde_json::{json, to_value};
        let dir = tempdir().unwrap();
        let profile = Profile::isolated(dir.path()).unwrap();
        std::fs::create_dir_all(profile.database().parent().unwrap()).unwrap();
        let mut db = Connection::open(profile.database()).unwrap();
        db.pragma_update(None, "foreign_keys", true).unwrap();
        migrate(&mut db, &CHAT_MIGRATIONS[..schema]).unwrap();
        let limits = json!({"seconds":90,"requests":7,"concurrency":2,"depth":2,"children":4,"spendUsd":0.5});
        let draft = format!(
            "limits-v1:{}",
            json!({"selection":"account","limits":limits})
        );
        let budget = json!({"seconds":90,"requestLimit":7,"limits":limits,"requests":2,"children":1,"depth":0,"deadline":"2026-12-23T13:04:00Z","reservedUsd":0.058062});
        let destination = json!({"accountId":"a","accountName":"Studio","provider":"openAi","endpoint":"http://localhost:8080","model":"first","revision":7,"reasoning":null});
        let proposal = |id: &str| json!({"id":id,"name":"mcp_test","label":"Fixture","arguments":{},"destination":"Local","scope":"Ask","canApprove":true,"policy":5});
        let mut fork_call = proposal("done");
        for (name, value) in [
            ("status", json!("completed")),
            ("result", json!("saved")),
            ("citations", json!([])),
        ] {
            fork_call[name] = value;
        }
        let tx = db.transaction().unwrap();
        tx.execute_batch(r#"
            INSERT INTO accounts VALUES ('a','openAi','Studio','http://localhost:8080',7,NULL,'["first"]','[]');
            INSERT INTO projects(id,name,instructions) VALUES('p','Work','');
            INSERT INTO conversations(id,head,updated_at,project_id) VALUES('main','live','now','p');
            INSERT INTO conversations(id,parent_id,updated_at,relation,fork_point,project_id) VALUES('fork','main','now','fork','prior/assistant','p');
            INSERT INTO integrations VALUES('server','Tool','mcp',2,'{}',NULL,NULL);
            INSERT INTO permissions VALUES('server','p','run','fingerprint','ask',NULL);
            UPDATE local_profile SET policy=5,selected_chat='fork';
        "#).unwrap();
        if schema >= 10 {
            tx.execute_batch(r#"
                INSERT INTO repositories VALUES('repo','/fixture','repo-id');
                INSERT INTO checkouts VALUES('wt','repo','/fixture','/fixture/.git','wt-id','demo','managed',0);
                UPDATE conversations SET checkout_id='wt' WHERE id='main';
                UPDATE projects SET coding='inspect' WHERE id='p';
                INSERT INTO github_pulls VALUES('github.com','owner/project',7,NULL);
                INSERT INTO github_links VALUES('main','github.com','owner/project',7);
            "#).unwrap();
        }
        tx.execute("INSERT INTO runs(id,conversation_id,destination,context,status,checkpoint,usage,created_at,budget,root_run)
            VALUES('live','main',?1,'[]','streaming','partial',?2,'now',?3,'live')",
            rusqlite::params![destination.to_string(),r#"{"estimated":false,"inputEstimated":false,"outputEstimated":false}"#,budget.to_string()]).unwrap();
        tx.execute(
            "INSERT INTO message_parts VALUES('live/user','live','user',0,'question')",
            [],
        )
        .unwrap();
        tx.execute("INSERT INTO fork_turns SELECT 'fork',0,'prior',destination,'ask','answer','completed',NULL,usage,0,0,0,'[]',?1 FROM runs",[json!([fork_call]).to_string()]).unwrap();
        tx.execute(
            "UPDATE conversations SET draft='next',draft_selection=?1 WHERE id='fork'",
            [&draft],
        )
        .unwrap();
        if schema == 11 {
            tx.execute_batch("INSERT INTO artifacts VALUES('main','doc','Title','v1','now',NULL,NULL,0);
             INSERT INTO artifact_revisions VALUES('main','doc','v1',1,'markdown','source',NULL,'user','now',NULL,NULL,0);
             UPDATE artifacts SET draft='draft',draft_base='v1',draft_version=1 WHERE id='doc';").unwrap();
        }
        for (id, status, decision) in [
            ("done", "completed", Some("approve")),
            ("waiting", "approval", None),
            ("busy", "running", Some("approve")),
            ("lost", "uncertain", Some("approve")),
        ] {
            tx.execute("INSERT INTO actions(id,run_id,proposal,status,decision,result) VALUES(?1,'live',?2,?3,?4,'saved')",rusqlite::params![id,proposal(id).to_string(),status,decision]).unwrap();
        }
        tx.commit().unwrap();
        drop(db);
        for _ in 0..2 {
            let engine = Engine::open(profile.clone()).unwrap();
            let main = to_value(engine.load_chat("main").unwrap()).unwrap();
            let turn = &main["turns"][0];
            assert_eq!(turn["status"], "interrupted");
            assert_eq!(turn["text"], "partial");
            assert_eq!(turn["budget"], budget);
            assert_eq!(turn["calls"][0]["result"], "saved");
            for (index, status) in ["completed", "expired", "uncertain", "uncertain"]
                .iter()
                .enumerate()
            {
                assert_eq!(turn["calls"][index]["status"], *status);
            }
            let fork = to_value(engine.load_chat("fork").unwrap()).unwrap();
            assert_eq!(fork["draft"]["selection"], draft);
            assert_eq!(fork["turns"][0]["calls"][0]["result"], "saved");
            let db = engine.db.lock().unwrap();
            assert_eq!(db.query_row("SELECT count(*) FROM permissions WHERE project='p' AND mode='ask' AND fingerprint='fingerprint'",[],|r|r.get::<_,i64>(0)).unwrap(),1);
            assert_eq!(
                db.query_row("SELECT count(*) FROM checkouts", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                i64::from(schema >= 10)
            );
            assert_eq!(
                db.query_row("SELECT count(*) FROM artifacts", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                i64::from(schema == 11)
            );
            assert!(!db
                .prepare("SELECT 1 FROM schedules")
                .unwrap()
                .exists([])
                .unwrap());
            if schema == 11 {
                assert!(db
                    .prepare("SELECT 1 FROM artifacts WHERE draft='draft' AND selected='v1'")
                    .unwrap()
                    .exists([])
                    .unwrap());
            }
            if schema >= 10 {
                assert!(db
                    .query_row(
                        "SELECT c.checkout_id='wt' AND p.coding='inspect' AND g.number=7
                    FROM conversations c JOIN projects p ON c.project_id=p.id
                    JOIN github_links g ON g.chat=c.id WHERE c.id='main'",
                        [],
                        |r| r.get::<_, bool>(0)
                    )
                    .unwrap());
            }
            assert_eq!(
                db.query_row("SELECT policy FROM local_profile", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                5 + i64::from(schema >= 10)
            );
        }
    }

    fn upgrade_populated_profile(schema: usize) {
        use crate::engine::{Engine, Profile};
        use serde_json::{json, to_value};

        let with_tree = schema >= 4;
        let with_library = schema >= 6;
        let dir = tempdir().unwrap();
        let profile = Profile::isolated(dir.path()).unwrap();
        let path = profile.database();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut db = Connection::open(&path).unwrap();
        db.pragma_update(None, "foreign_keys", true).unwrap();
        migrate(&mut db, &CHAT_MIGRATIONS[..3]).unwrap();
        let tx = db.transaction().unwrap();
        tx.execute_batch(
            r#"
            INSERT INTO accounts VALUES ('a','openAi','Studio','http://localhost:8080',7,
                'key-ref','["manual"]','["first"]');
            INSERT INTO conversations VALUES ('thread','next','2026-12-21');
        "#,
        )
        .unwrap();
        for (id, prompt, parent, context) in [
            ("a", "First attempt", None, json!([])),
            ("b", "Selected variant", None, json!([])),
            ("next", "Continue", Some("b"), json!(["b/user"])),
        ] {
            let destination = json!({"accountId":"a", "accountName":"Studio", "provider":"openAi",
                "endpoint":"http://localhost:8080", "model":"first", "revision":7, "reasoning":null});
            let usage = json!({"input":8,"output":4,"estimated":false,"inputEstimated":false,
                "outputEstimated":false,"cost":0.01,"priceDate":"2026-12-21"});
            tx.execute(
                "INSERT INTO runs VALUES(?1,'thread',?2,?3,?4,'completed','',?5,NULL,'2026-12-21')",
                rusqlite::params![
                    id,
                    parent,
                    destination.to_string(),
                    context.to_string(),
                    usage.to_string()
                ],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO message_parts VALUES(?1||'/user',?1,'user',0,?2),
                                                (?1||'/assistant',?1,'assistant',0,'reply '||?1)",
                [id, prompt],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO run_events VALUES (?1,0,'completed','2026-12-21')",
                [id],
            )
            .unwrap();
        }
        tx.commit().unwrap();
        if with_tree {
            migrate(&mut db, &CHAT_MIGRATIONS[..4]).unwrap();
            db.execute_batch(
                r#"UPDATE conversations SET expanded=1,starred=1;
                 INSERT INTO runs(id,conversation_id,parent,destination,context,status,usage,created_at)
                 SELECT 'other',conversation_id,parent,destination,'["b/user","b/assistant"]',
                        status,usage,created_at FROM runs WHERE id='next';
                 INSERT INTO message_parts VALUES
                     ('other/user','other','user',0,'Sibling'),
                     ('other/assistant','other','assistant',0,'Other answer');
                 INSERT INTO conversations(id,updated_at,parent_id,relation,fork_point,title)
                 VALUES ('child','2026-12-22','thread','child',NULL,'Separate'),
                        ('branch','2026-12-23','child','fork','b/assistant','Snapshot');
                 UPDATE conversations SET draft='Unsent',draft_selection='choice',review_draft=1
                 WHERE id='branch';
                 UPDATE local_profile SET selected_chat='branch',new_draft='Standalone';"#,
            )
            .unwrap();
            if !with_library {
                db.execute_batch(
                    "INSERT INTO fork_turns
                     SELECT 'branch',0,id,destination,'Selected variant','reply b',status,NULL,
                            usage,0,0,1 FROM runs WHERE id='b';",
                )
                .unwrap();
            }
        }
        if with_library {
            migrate(&mut db, &CHAT_MIGRATIONS[..schema]).unwrap();
            // Seed the on-disk 0.5 format, not the current import path.
            db.execute_batch(
                r#"INSERT INTO projects VALUES ('p','Field guide','Use metric',1,4);
                   UPDATE conversations SET project_id='p' WHERE id IN ('child','branch');
                   UPDATE conversations SET temporary=1 WHERE id='child';
                   UPDATE local_profile SET personal_enabled=1,memory_revision=3;
                   INSERT INTO memories VALUES ('one',NULL,'Prefer trains','Saved',2),
                                               ('two','p','Visit Vienna','Saved',1);
                   INSERT INTO prompts VALUES ('brief','Brief','Draft a guide');
                   INSERT INTO exclusions VALUES ('branch','memory/one'),('branch','b/assistant');
                   INSERT INTO file_blobs VALUES (1,CAST('Pier 6' AS BLOB),'a'),
                                                 (2,CAST('Ferry 07:15' AS BLOB),'b');
                   INSERT INTO file_sources VALUES
                     ('chat-copy','note','branch',NULL,'notes.md',6,1,'a','text/markdown','direct','ready',NULL,1),
                     ('schedule','schedule',NULL,'p','times.txt',11,2,'b','text/plain','search','ready',NULL,2);
                   INSERT INTO file_refs VALUES ('branch','b','note',1,'notes.md',1);
                   INSERT INTO file_passages VALUES (1,2,'line 1','Ferry 07:15');
                   UPDATE runs SET sources='[{"kind":"passage","label":"times.txt · line 1",
                       "sourceId":"schedule","version":2,"digest":"original"}]' WHERE id='b';
                   INSERT INTO fork_turns
                   SELECT 'branch',0,id,destination,'Selected variant','reply b',status,NULL,
                          usage,0,0,1,sources FROM runs WHERE id='b';"#,
            )
            .unwrap();
        }
        drop(db);

        let engine = Engine::open(profile).unwrap();
        let list = to_value(engine.list_chats().unwrap()).unwrap();
        let summary = list
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "thread")
            .unwrap();
        assert_eq!(summary["preview"], "Selected variant");
        assert_eq!(summary["selected"], !with_tree);
        assert_eq!(summary["relation"], "root");
        let chat = to_value(engine.load_chat("thread").unwrap()).unwrap();
        let empty_draft = json!({"text":"", "selection":"", "review":false});
        assert_eq!(chat["draft"], empty_draft);
        if with_tree {
            assert_eq!(list[0]["id"], "branch");
            assert_eq!(list[0]["selected"], true);
            assert_eq!(list[0]["parentId"], "child");
            assert_eq!(list[1]["parentId"], "thread");
            assert_eq!(list[0]["forkPoint"], "b/assistant");
            assert_eq!(list[0]["temporary"], false);
            assert_eq!(summary["expanded"], true);
            assert_eq!(summary["starred"], true);
            let fork = to_value(engine.load_chat("branch").unwrap()).unwrap();
            assert_eq!(
                fork["draft"],
                json!({"text":"Unsent","selection":"choice","review":true})
            );
            assert_eq!(fork["turns"][0]["text"], "reply b");
            assert_eq!(fork["turns"][0]["replyExcluded"], true);
            assert_eq!(engine.new_draft().unwrap().text, "Standalone");
            let library = to_value(engine.library(Some("branch"), None).unwrap()).unwrap();
            if with_library {
                assert_eq!(list[0]["projectId"], "p");
                assert_eq!(list[1]["temporary"], true);
                let temp = to_value(engine.library(Some("child"), None).unwrap()).unwrap();
                assert_eq!(temp["memories"], json!([]));
                assert_eq!(library["personalEnabled"], true);
                assert_eq!(library["project"]["memoryEnabled"], true);
                assert_eq!(library["project"]["revision"], 4);
                assert_eq!(library["prompts"][0]["body"], "Draft a guide");
                assert_eq!(library["memories"][0]["body"], "Prefer trains");
                assert_eq!(library["files"][1]["version"], 2);
                let citation = &fork["turns"][0]["sources"][0];
                assert_eq!(citation, &chat["turns"][0]["sources"][0]);
                assert_eq!(citation["digest"], "original");
                assert_eq!(citation["label"], "times.txt · line 1");
                let input = serde_json::from_value(json!({
                    "chatId":"branch","head":"b","prompt":"Ferry",
                    "accountId":"a","revision":7,"model":"first"
                }))
                .unwrap();
                let review = to_value(engine.inspect_chat(&input).unwrap()).unwrap();
                let content = review["history"].to_string();
                for kept in ["Use metric", "Visit Vienna", "Ferry 07:15", "Pier 6"] {
                    assert!(content.contains(kept));
                }
                for omitted in ["Prefer trains", "reply b", "Draft a guide"] {
                    assert!(!content.contains(omitted));
                }
                let db = engine.db.lock().unwrap();
                for table in ["integrations", "permissions", "actions"] {
                    assert!(!db
                        .prepare(&format!("SELECT 1 FROM {table}"))
                        .unwrap()
                        .exists([])
                        .unwrap());
                }
                assert!(db
                    .prepare(
                        "SELECT 1 FROM file_refs
                         WHERE chat_id='branch' AND run_id='b' AND blob_id=1",
                    )
                    .unwrap()
                    .exists([])
                    .unwrap());
            } else {
                assert!(list[0]["projectId"].is_null());
                assert_eq!(fork["turns"][0]["sources"], json!([]));
                assert_eq!(library["personalEnabled"], false);
                for field in ["projects", "prompts", "memories", "files"] {
                    assert_eq!(library[field], json!([]));
                }
            }
        } else {
            assert_eq!(to_value(engine.new_draft().unwrap()).unwrap(), empty_draft);
        }
        let first = &chat["turns"][0];
        assert_eq!(first["variants"], json!(["a", "b"]));
        assert_eq!(first["accountName"], "Studio");
        assert_eq!(first["model"], "first");
        assert_eq!(first["replyExcluded"], true);
        assert_eq!(chat["turns"][1]["text"], "reply next");
        if with_tree {
            assert_eq!(chat["usage"]["input"], 32);
            assert_eq!(chat["usage"]["cost"], 0.04);
            // The alternative predates the exclusion on the selected path.
            // Its immutable manifest must not re-authorize the omitted reply.
            let sibling = to_value(engine.select_variant("thread", "other").unwrap()).unwrap();
            assert_eq!(sibling["turns"][0]["replyExcluded"], true);
            let input = serde_json::from_value(json!({
                "chatId":"thread","head":"other","prompt":"Continue",
                "accountId":"a","revision":7,"model":"first"
            }))
            .unwrap();
            let plan = to_value(engine.inspect_chat(&input).unwrap()).unwrap();
            assert!(!plan.to_string().contains("reply b"));
            assert_eq!(plan["history"][0]["content"], "Selected variant");
        } else {
            assert_eq!(chat["usage"]["input"], 24);
            assert_eq!(chat["usage"]["cost"], 0.03);
        }
        let alternative = to_value(engine.select_variant("thread", "a").unwrap()).unwrap();
        assert_eq!(alternative["turns"][0]["prompt"], "First attempt");
        let account = &engine.list_accounts().unwrap()[0];
        assert!(account.has_key);
        assert_eq!(account.revision, 7);
        assert_eq!(account.models, ["first", "manual"]);
        assert_eq!(account.manual_models, ["manual"]);
        let db = engine.db.lock().unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM run_events", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            3
        );
        assert_eq!(
            db.query_row("SELECT key_ref FROM accounts", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "key-ref"
        );
        assert!(!db
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .exists([])
            .unwrap());
    }

    #[test]
    fn rejects_legacy_or_newer_schema_instead_of_migrating_it() {
        let mut db = Connection::open_in_memory().unwrap();
        run_migrations(&mut db).unwrap();
        assert!(migrate(&mut db, CHAT_MIGRATIONS).is_err());
        assert!(!has_table(&db, "local_profile"));

        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db, CHAT_MIGRATIONS).unwrap();
        db.execute(
            "INSERT INTO schema_migrations VALUES (99, 'future', 'later')",
            [],
        )
        .unwrap();
        assert!(migrate(&mut db, CHAT_MIGRATIONS).is_err());
    }

    #[test]
    fn failed_migration_rolls_back_schema_and_history_together() {
        let mut db = Connection::open_in_memory().unwrap();
        let broken = [(1, "broken", "CREATE TABLE partial(id); INVALID SQL")];
        assert!(migrate(&mut db, &broken).is_err());
        assert!(!has_table(&db, "partial"));
        migrate(&mut db, CHAT_MIGRATIONS).unwrap();
    }
}
