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
        use crate::engine::{Engine, Profile};
        use serde_json::{json, to_value};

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
        drop(db);

        let engine = Engine::open(profile).unwrap();
        let summary = &to_value(engine.list_chats().unwrap()).unwrap()[0];
        assert_eq!(summary["preview"], "Selected variant");
        assert_eq!(summary["selected"], true);
        assert_eq!(summary["relation"], "root");
        let chat = to_value(engine.load_chat("thread").unwrap()).unwrap();
        let empty_draft = json!({"text":"", "selection":"", "review":false});
        assert_eq!(chat["draft"], empty_draft);
        assert_eq!(to_value(engine.new_draft().unwrap()).unwrap(), empty_draft);
        let first = &chat["turns"][0];
        assert_eq!(first["variants"], json!(["a", "b"]));
        assert_eq!(first["accountName"], "Studio");
        assert_eq!(first["model"], "first");
        assert_eq!(first["replyExcluded"], true);
        assert_eq!(chat["turns"][1]["text"], "reply next");
        assert_eq!(chat["usage"]["input"], 24);
        assert_eq!(chat["usage"]["cost"], 0.03);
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
