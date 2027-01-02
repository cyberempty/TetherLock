//! SQLite storage in the portable folder.
use crate::model::{Config, MonitorStatus, Registration};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::path::Path;

pub struct Store {
    db: Connection,
}

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub when: String,
    pub kind: String,
    pub detail: String,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Store> {
        std::fs::create_dir_all(dir)?;
        let db = Connection::open(dir.join("tetherlock.db"))?;
        db.busy_timeout(std::time::Duration::from_secs(3))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS events(id INTEGER PRIMARY KEY, ts TEXT NOT NULL, kind TEXT NOT NULL, detail TEXT NOT NULL);",
        )?;
        Ok(Store { db })
    }

    fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let v: Option<String> = self.db.query_row("SELECT value FROM kv WHERE key=?1", [key], |r| r.get(0)).optional()?;
        Ok(match v {
            Some(s) => Some(serde_json::from_str(&s)?),
            None => None,
        })
    }

    fn put<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        self.db.execute(
            "INSERT INTO kv(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    pub fn config(&self) -> Result<Config> {
        Ok(self.get("config")?.unwrap_or_default())
    }
    /// Updates the configuration in a transaction, so concurrent changes by
    /// the monitor and the window are not lost.
    pub fn update_config(&self, f: impl FnOnce(&mut Config)) -> Result<Config> {
        self.db.execute_batch("BEGIN IMMEDIATE")?;
        let result = self.config().and_then(|mut c| {
            f(&mut c);
            self.put("config", &c)?;
            Ok(c)
        });
        self.db.execute_batch(if result.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        result
    }
    /// All registered keys. Reads the single-key entry of version 2.0 too.
    pub fn registrations(&self) -> Result<Vec<Registration>> {
        if let Some(list) = self.get("registrations")? {
            return Ok(list);
        }
        Ok(self.get::<Registration>("registration")?.into_iter().collect())
    }
    pub fn set_registrations(&self, list: &[Registration]) -> Result<()> {
        self.put("registrations", &list)?;
        self.db.execute("DELETE FROM kv WHERE key='registration'", [])?;
        Ok(())
    }
    pub fn status(&self) -> Result<MonitorStatus> {
        Ok(self.get("status")?.unwrap_or_default())
    }
    pub fn set_status(&self, s: &MonitorStatus) -> Result<()> {
        self.put("status", s)
    }
    pub fn number(&self, name: &str) -> u64 {
        self.get::<u64>(name).ok().flatten().unwrap_or(0)
    }
    pub fn set_number(&self, name: &str, v: u64) -> Result<()> {
        self.put(name, &v)
    }
    pub fn flag(&self, name: &str) -> bool {
        self.get::<bool>(name).ok().flatten().unwrap_or(false)
    }
    pub fn set_flag(&self, name: &str, v: bool) -> Result<()> {
        self.put(name, &v)
    }
    /// A short piece of text left for the window to pick up once, such as a
    /// notice from the monitor (empty string when there is none).
    pub fn string(&self, name: &str) -> String {
        self.get::<String>(name).ok().flatten().unwrap_or_default()
    }
    pub fn set_string(&self, name: &str, v: &str) -> Result<()> {
        self.put(name, &v)
    }

    pub fn log(&self, when: &str, kind: &str, detail: &str) {
        // A logging error must never stop protection.
        let _ = self.db.execute("INSERT INTO events(ts,kind,detail) VALUES(?1,?2,?3)", params![when, kind, detail]);
        let _ = self.db.execute("DELETE FROM events WHERE id <= (SELECT MAX(id) FROM events) - 5000", []);
    }
    pub fn events(&self, limit: u32) -> Result<Vec<LogEntry>> {
        let mut st = self.db.prepare("SELECT ts,kind,detail FROM events ORDER BY id DESC LIMIT ?1")?;
        let rows = st.query_map([limit], |r| Ok(LogEntry { when: r.get(0)?, kind: r.get(1)?, detail: r.get(2)? }))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    pub fn clear_events(&self) -> Result<()> {
        self.db.execute("DELETE FROM events", [])?;
        Ok(())
    }
}
