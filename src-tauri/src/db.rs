//! SQLite persistence for provider configurations, user preferences and task
//! history. The database lives next to the onboarding file in the AERO app
//! data folder: `%APPDATA%/com.aero.desktop/aero.db`.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::providers;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub provider: String,
    pub model: String,
    pub base_url: Option<String>,
    pub verified: bool,
    pub latency_ms: Option<u64>,
    pub is_active: bool,
    /// Filled in from Windows Credential Manager by the command layer; not a DB column.
    pub has_key: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TaskRecord {
    pub id: String,
    pub title: String,
    pub prompt: String,
    /// queued | running | completed | failed | cancelled | paused
    pub status: String,
    pub stage: String,
    pub summary: String,
    pub result: String,
    pub error: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: Option<String>,
}

fn db_error(error: impl std::fmt::Display) -> String {
    format!("Local database error: {error}")
}

pub struct Database {
    path: PathBuf,
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(db_error)?;
        }
        let conn = Connection::open(path).map_err(db_error)?;
        conn.busy_timeout(Duration::from_secs(5)).map_err(db_error)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )
        .map_err(db_error)?;

        let db = Self {
            path: path.to_path_buf(),
            conn: Mutex::new(conn),
        };
        db.migrate()?;
        Ok(db)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn migrate(&self) -> Result<(), String> {
        let conn = self.lock();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS preferences (
                 key TEXT PRIMARY KEY,
                 value TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS provider_configs (
                 provider TEXT PRIMARY KEY,
                 model TEXT NOT NULL,
                 base_url TEXT,
                 verified INTEGER NOT NULL DEFAULT 0,
                 latency_ms INTEGER,
                 is_active INTEGER NOT NULL DEFAULT 0,
                 updated_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS tasks (
                 id TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 prompt TEXT NOT NULL,
                 status TEXT NOT NULL,
                 stage TEXT NOT NULL DEFAULT '',
                 summary TEXT NOT NULL DEFAULT '',
                 result TEXT NOT NULL DEFAULT '',
                 error TEXT,
                 provider TEXT,
                 model TEXT,
                 created_at TEXT NOT NULL,
                 updated_at TEXT NOT NULL,
                 completed_at TEXT
             );
             CREATE INDEX IF NOT EXISTS idx_tasks_created_at ON tasks(created_at DESC);",
        )
        .map_err(db_error)?;

        // One configuration row per catalogue provider, with Stitch defaults.
        // Existing user rows are never overwritten.
        for spec in providers::PROVIDERS {
            conn.execute(
                "INSERT OR IGNORE INTO provider_configs
                     (provider, model, base_url, verified, latency_ms, is_active, updated_at)
                 VALUES (?1, ?2, ?3, 0, NULL, 0, ?4)",
                params![
                    spec.id,
                    spec.models[0],
                    spec.default_base_url,
                    crate::onboarding::now_iso()
                ],
            )
            .map_err(db_error)?;
        }
        Ok(())
    }

    /* ------------------------------------------------------------------ */
    /* Preferences                                                         */
    /* ------------------------------------------------------------------ */

    pub fn get_preference_raw(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.lock();
        conn.query_row(
            "SELECT value FROM preferences WHERE key = ?1",
            params![key],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(db_error)
    }

    pub fn set_preference_raw(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO preferences (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, crate::onboarding::now_iso()],
        )
        .map_err(db_error)?;
        Ok(())
    }

    /* ------------------------------------------------------------------ */
    /* Provider configurations                                             */
    /* ------------------------------------------------------------------ */

    fn config_from_row(row: &Row<'_>) -> rusqlite::Result<ProviderConfig> {
        Ok(ProviderConfig {
            provider: row.get(0)?,
            model: row.get(1)?,
            base_url: row.get(2)?,
            verified: row.get::<_, i64>(3)? != 0,
            latency_ms: row.get::<_, Option<i64>>(4)?.map(|v| v.max(0) as u64),
            is_active: row.get::<_, i64>(5)? != 0,
            has_key: false,
        })
    }

    pub fn list_provider_configs(&self) -> Result<Vec<ProviderConfig>, String> {
        let conn = self.lock();
        let mut stmt = conn
            .prepare(
                "SELECT provider, model, base_url, verified, latency_ms, is_active
                 FROM provider_configs",
            )
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], Self::config_from_row)
            .map_err(db_error)?;
        let mut configs = Vec::new();
        for row in rows {
            configs.push(row.map_err(db_error)?);
        }
        // Stable catalogue order regardless of insertion order.
        configs.sort_by_key(|config| {
            providers::PROVIDERS
                .iter()
                .position(|spec| spec.id == config.provider)
                .unwrap_or(usize::MAX)
        });
        Ok(configs)
    }

    pub fn get_active_provider_config(&self) -> Result<Option<ProviderConfig>, String> {
        let conn = self.lock();
        conn.query_row(
            "SELECT provider, model, base_url, verified, latency_ms, is_active
             FROM provider_configs WHERE is_active = 1 LIMIT 1",
            [],
            Self::config_from_row,
        )
        .optional()
        .map_err(db_error)
    }

    pub fn get_provider_config(&self, provider: &str) -> Result<Option<ProviderConfig>, String> {
        let conn = self.lock();
        conn.query_row(
            "SELECT provider, model, base_url, verified, latency_ms, is_active
             FROM provider_configs WHERE provider = ?1",
            params![provider],
            Self::config_from_row,
        )
        .optional()
        .map_err(db_error)
    }

    /// Upserts a provider configuration. When `config.is_active` is true it
    /// becomes the single active provider. `latency_ms` and `verified` are
    /// stored as supplied; the command layer decides whether they are trustworthy.
    pub fn save_provider_config(&self, config: &ProviderConfig) -> Result<(), String> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(db_error)?;
        let now = crate::onboarding::now_iso();
        if config.is_active {
            tx.execute("UPDATE provider_configs SET is_active = 0, updated_at = ?1 WHERE is_active = 1", params![now])
                .map_err(db_error)?;
        }
        tx.execute(
            "INSERT INTO provider_configs
                 (provider, model, base_url, verified, latency_ms, is_active, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(provider) DO UPDATE SET
                 model = excluded.model,
                 base_url = excluded.base_url,
                 verified = excluded.verified,
                 latency_ms = excluded.latency_ms,
                 is_active = excluded.is_active,
                 updated_at = excluded.updated_at",
            params![
                config.provider,
                config.model,
                config.base_url,
                if config.verified { 1_i64 } else { 0_i64 },
                config.latency_ms.map(|v| v as i64),
                if config.is_active { 1_i64 } else { 0_i64 },
                now
            ],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(())
    }

    /// Marks a provider as no longer verified (for example after its key was
    /// removed). Leaves the rest of the configuration intact.
    pub fn mark_provider_unverified(&self, provider: &str) -> Result<(), String> {
        let conn = self.lock();
        conn.execute(
            "UPDATE provider_configs SET verified = 0, latency_ms = NULL, updated_at = ?1 WHERE provider = ?2",
            params![crate::onboarding::now_iso(), provider],
        )
        .map_err(db_error)?;
        Ok(())
    }

    /// Removes every provider configuration and restores catalogue defaults
    /// with no active provider. Used by "Reset setup".
    pub fn reset_provider_configs(&self) -> Result<(), String> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(db_error)?;
        tx.execute("DELETE FROM provider_configs", []).map_err(db_error)?;
        let now = crate::onboarding::now_iso();
        for spec in providers::PROVIDERS {
            tx.execute(
                "INSERT INTO provider_configs
                     (provider, model, base_url, verified, latency_ms, is_active, updated_at)
                 VALUES (?1, ?2, ?3, 0, NULL, 0, ?4)",
                params![spec.id, spec.models[0], spec.default_base_url, now],
            )
            .map_err(db_error)?;
        }
        tx.commit().map_err(db_error)?;
        Ok(())
    }

    /* ------------------------------------------------------------------ */
    /* Tasks                                                               */
    /* ------------------------------------------------------------------ */

    fn task_from_row(row: &Row<'_>) -> rusqlite::Result<TaskRecord> {
        Ok(TaskRecord {
            id: row.get(0)?,
            title: row.get(1)?,
            prompt: row.get(2)?,
            status: row.get(3)?,
            stage: row.get(4)?,
            summary: row.get(5)?,
            result: row.get(6)?,
            error: row.get(7)?,
            provider: row.get(8)?,
            model: row.get(9)?,
            created_at: row.get(10)?,
            updated_at: row.get(11)?,
            completed_at: row.get(12)?,
        })
    }

    const TASK_COLUMNS: &'static str = "id, title, prompt, status, stage, summary, result, error, provider, model, created_at, updated_at, completed_at";

    pub fn insert_task(&self, task: &TaskRecord) -> Result<(), String> {
        let conn = self.lock();
        conn.execute(
            &format!(
                "INSERT INTO tasks ({}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                Self::TASK_COLUMNS
            ),
            params![
                task.id,
                task.title,
                task.prompt,
                task.status,
                task.stage,
                task.summary,
                task.result,
                task.error,
                task.provider,
                task.model,
                task.created_at,
                task.updated_at,
                task.completed_at
            ],
        )
        .map_err(db_error)?;
        Ok(())
    }

    pub fn update_task(&self, task: &TaskRecord) -> Result<(), String> {
        let conn = self.lock();
        let changed = conn
            .execute(
                "UPDATE tasks SET
                     title = ?2, prompt = ?3, status = ?4, stage = ?5, summary = ?6,
                     result = ?7, error = ?8, provider = ?9, model = ?10,
                     updated_at = ?11, completed_at = ?12
                 WHERE id = ?1",
                params![
                    task.id,
                    task.title,
                    task.prompt,
                    task.status,
                    task.stage,
                    task.summary,
                    task.result,
                    task.error,
                    task.provider,
                    task.model,
                    task.updated_at,
                    task.completed_at
                ],
            )
            .map_err(db_error)?;
        if changed == 0 {
            return Err("The task no longer exists in local history.".to_string());
        }
        Ok(())
    }

    pub fn list_tasks(&self, limit: Option<u32>) -> Result<Vec<TaskRecord>, String> {
        let conn = self.lock();
        let sql = format!(
            "SELECT {} FROM tasks ORDER BY created_at DESC, rowid DESC LIMIT ?1",
            Self::TASK_COLUMNS
        );
        let limit = limit.map(|v| v as i64).unwrap_or(-1);
        let mut stmt = conn.prepare(&sql).map_err(db_error)?;
        let rows = stmt
            .query_map(params![limit], Self::task_from_row)
            .map_err(db_error)?;
        let mut tasks = Vec::new();
        for row in rows {
            tasks.push(row.map_err(db_error)?);
        }
        Ok(tasks)
    }

    pub fn get_task(&self, id: &str) -> Result<Option<TaskRecord>, String> {
        let conn = self.lock();
        conn.query_row(
            &format!("SELECT {} FROM tasks WHERE id = ?1", Self::TASK_COLUMNS),
            params![id],
            Self::task_from_row,
        )
        .optional()
        .map_err(db_error)
    }

    pub fn delete_task(&self, id: &str) -> Result<bool, String> {
        let conn = self.lock();
        let changed = conn.execute("DELETE FROM tasks WHERE id = ?1", params![id]).map_err(db_error)?;
        Ok(changed > 0)
    }

    pub fn clear_tasks(&self) -> Result<usize, String> {
        let conn = self.lock();
        conn.execute("DELETE FROM tasks", []).map_err(db_error)
    }

    pub fn clear_task_history(&self) -> Result<usize, String> {
        // Running tasks are cancelled by the command layer first; anything left
        // in a non-terminal state at this point can no longer report back.
        let conn = self.lock();
        let changed = conn
            .execute(
                "DELETE FROM tasks WHERE status IN ('completed', 'failed', 'cancelled', 'paused')",
                [],
            )
            .map_err(db_error)?;
        Ok(changed)
    }

    /// Marks any tasks left mid-flight by a previous process as interrupted,
    /// so history never shows a stale spinner after AERO restarts.
    pub fn recover_interrupted_tasks(&self) -> Result<usize, String> {
        let conn = self.lock();
        let now = crate::onboarding::now_iso();
        let changed = conn
            .execute(
                "UPDATE tasks
                 SET status = 'failed',
                     stage = 'Interrupted',
                     summary = 'AERO closed before this task finished. Submit it again to retry.',
                     error = 'AERO was closed while the task was running.',
                     updated_at = ?1,
                     completed_at = ?1
                 WHERE status IN ('queued', 'running')",
                params![now],
            )
            .map_err(db_error)?;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(name: &str) -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aero-test-{}-{}.db", name, uuid::Uuid::new_v4()));
        (Database::open(&path).unwrap(), path)
    }

    fn sample_config(provider: &str, active: bool) -> ProviderConfig {
        let spec = providers::find(provider).unwrap();
        ProviderConfig {
            provider: provider.to_string(),
            model: spec.models[0].to_string(),
            base_url: spec.default_base_url.map(str::to_string),
            verified: true,
            latency_ms: Some(118),
            is_active: active,
            has_key: false,
        }
    }

    #[test]
    fn seeds_one_default_config_per_provider_with_no_active() {
        let (db, path) = temp_db("seed");
        let configs = db.list_provider_configs().unwrap();
        assert_eq!(configs.len(), 7);
        assert!(configs.iter().all(|c| !c.is_active && !c.verified && c.latency_ms.is_none()));
        assert_eq!(configs[0].provider, "openai");
        assert_eq!(configs[0].model, "gpt-6.3-astra");
        let ollama = configs.iter().find(|c| c.provider == "ollama").unwrap();
        assert_eq!(ollama.base_url.as_deref(), Some("http://localhost:11434/v1"));
        assert!(db.get_active_provider_config().unwrap().is_none());
        drop(db);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn saving_active_provider_switches_the_single_active_row() {
        let (db, path) = temp_db("active");
        db.save_provider_config(&sample_config("openai", true)).unwrap();
        db.save_provider_config(&sample_config("gemini", true)).unwrap();

        let active = db.get_active_provider_config().unwrap().unwrap();
        assert_eq!(active.provider, "gemini");
        assert_eq!(active.latency_ms, Some(118));
        let configs = db.list_provider_configs().unwrap();
        assert_eq!(configs.iter().filter(|c| c.is_active).count(), 1);
        assert!(!configs.iter().find(|c| c.provider == "openai").unwrap().is_active);

        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn reset_restores_defaults_and_removes_active() {
        let (db, path) = temp_db("reset");
        db.save_provider_config(&sample_config("ollama", true)).unwrap();
        db.reset_provider_configs().unwrap();
        assert!(db.get_active_provider_config().unwrap().is_none());
        let configs = db.list_provider_configs().unwrap();
        assert_eq!(configs.len(), 7);
        assert!(configs.iter().all(|c| !c.verified && !c.is_active));
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn task_round_trip_update_list_and_delete() {
        let (db, path) = temp_db("tasks");
        let mut a = TaskRecord {
            id: "a".into(),
            title: "First task".into(),
            prompt: "Do the first thing".into(),
            status: "queued".into(),
            stage: "Queued".into(),
            summary: String::new(),
            result: String::new(),
            error: None,
            provider: Some("openai".into()),
            model: Some("gpt-4.1".into()),
            created_at: "2026-01-01T10:00:00.000Z".into(),
            updated_at: "2026-01-01T10:00:00.000Z".into(),
            completed_at: None,
        };
        let b = TaskRecord {
            id: "b".into(),
            title: "Second task".into(),
            prompt: "Do the second thing".into(),
            status: "completed".into(),
            stage: "Completed".into(),
            summary: "All done".into(),
            result: "Detailed result".into(),
            error: None,
            provider: Some("ollama".into()),
            model: Some("qwen2.5:14b".into()),
            created_at: "2026-01-01T11:00:00.000Z".into(),
            updated_at: "2026-01-01T11:00:05.000Z".into(),
            completed_at: Some("2026-01-01T11:00:05.000Z".into()),
        };
        db.insert_task(&a).unwrap();
        db.insert_task(&b).unwrap();

        // Newest first, with optional limit.
        let all = db.list_tasks(None).unwrap();
        assert_eq!(all.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), vec!["b", "a"]);
        let recent = db.list_tasks(Some(1)).unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].id, "b");

        a.status = "completed".into();
        a.stage = "Completed".into();
        a.summary = "Finished".into();
        a.result = "Here is the answer".into();
        a.updated_at = "2026-01-01T10:00:09.000Z".into();
        a.completed_at = Some("2026-01-01T10:00:09.000Z".into());
        db.update_task(&a).unwrap();
        let stored = db.get_task("a").unwrap().unwrap();
        assert_eq!(stored.result, "Here is the answer");
        assert_eq!(stored.completed_at.as_deref(), Some("2026-01-01T10:00:09.000Z"));

        assert!(db.delete_task("a").unwrap());
        assert!(!db.delete_task("a").unwrap());
        assert!(db.get_task("a").unwrap().is_none());
        assert_eq!(db.clear_tasks().unwrap(), 1);
        assert!(db.list_tasks(None).unwrap().is_empty());

        drop(db);
        let _ = std::fs::remove_file(path.with_extension("db"));
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn interrupted_tasks_are_failed_on_recovery_and_history_clear_keeps_running() {
        let (db, path) = temp_db("recover");
        let mut t = TaskRecord {
            id: "t".into(),
            title: "T".into(),
            prompt: "P".into(),
            status: "running".into(),
            stage: "Contacting OpenAI".into(),
            summary: String::new(),
            result: String::new(),
            error: None,
            provider: None,
            model: None,
            created_at: "2026-01-01T10:00:00.000Z".into(),
            updated_at: "2026-01-01T10:00:00.000Z".into(),
            completed_at: None,
        };
        db.insert_task(&t).unwrap();
        assert_eq!(db.recover_interrupted_tasks().unwrap(), 1);
        let stored = db.get_task("t").unwrap().unwrap();
        assert_eq!(stored.status, "failed");
        assert!(stored.error.unwrap().contains("closed"));
        assert!(stored.completed_at.is_some());

        t.id = "done".into();
        t.status = "completed".into();
        db.insert_task(&t).unwrap();
        t.id = "live".into();
        t.status = "running".into();
        db.insert_task(&t).unwrap();
        assert_eq!(db.clear_task_history().unwrap(), 2);
        let left = db.list_tasks(None).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "live");

        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn preferences_are_key_value_json_compatible() {
        let (db, path) = temp_db("prefs");
        assert!(db.get_preference_raw("app").unwrap().is_none());
        db.set_preference_raw("app", "{\"autoListen\":true}").unwrap();
        assert_eq!(db.get_preference_raw("app").unwrap().as_deref(), Some("{\"autoListen\":true}"));
        db.set_preference_raw("app", "{\"autoListen\":false}").unwrap();
        assert_eq!(db.get_preference_raw("app").unwrap().as_deref(), Some("{\"autoListen\":false}"));
        drop(db);
        let _ = std::fs::remove_file(&path);
    }
}
