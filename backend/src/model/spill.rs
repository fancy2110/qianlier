//! Cold-tier body spill store.
//!
//! When the in-memory capture window (the hot tier) evicts an old proxy
//! record, the record's lightweight [`TrafficListRecord`] summary stays in
//! memory (the cold tier) while the full record — including request/response
//! bodies — is serialized to this SQLite database. Opening the detail view of
//! a cold record pages exactly that one record back. See
//! `docs/memory-budget.md` for the hot/cold contract.
//!
//! The database is a session-level disk cache: it lives in the app config
//! directory and is pruned by age/count. It does not replace the opt-in
//! `full_persistence` JSON session restore.

use super::traffic::{TrafficListRecord, TrafficRecord};
use rusqlite::Connection;
use std::path::Path;
use std::sync::Mutex;

const SPILL_DB_NAME: &str = "body_spill.db";
/// Default retention window for spilled records, in days.
pub const DEFAULT_RETENTION_DAYS: u32 = 7;

/// Persists full proxy records that have left the hot in-memory window.
pub struct BodySpillStore {
    connection: Mutex<Connection>,
    max_records: usize,
    retention_days: u32,
}

impl BodySpillStore {
    /// Open (creating if needed) the spill database inside `dir`.
    pub fn open(dir: &Path, max_records: usize, retention_days: u32) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir).map_err(|error| {
            std::io::Error::new(
                error.kind(),
                format!("create spill dir {}: {error}", dir.display()),
            )
        })?;
        let path = dir.join(SPILL_DB_NAME);
        let connection = Connection::open(&path).map_err(|error| {
            std::io::Error::other(format!("open spill db {}: {error}", path.display()))
        })?;
        // A body spill cache does not need the durability guarantees of
        // synchronous commits; WAL gives concurrent readers while the app
        // projects summaries and a background task writes.
        connection
            .pragma_update(None, "journal_mode", "WAL")
            .map_err(sqlite_io_error)?;
        connection
            .pragma_update(None, "synchronous", "NORMAL")
            .map_err(sqlite_io_error)?;
        connection
            .execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS spilled_records (
                    id          TEXT PRIMARY KEY,
                    started_at  INTEGER NOT NULL,
                    payload     TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_spilled_started
                    ON spilled_records (started_at);
                "#,
            )
            .map_err(sqlite_io_error)?;

        let store = Self {
            connection: Mutex::new(connection),
            max_records,
            retention_days,
        };
        store.prune();
        Ok(store)
    }

    /// Persist one full record. Only proxy HTTP records carry spillable
    /// bodies; callers should not spill Capture/VPN records.
    pub fn put(&self, record: &proxy::TrafficRecord) -> std::io::Result<()> {
        let payload = serde_json::to_string(record)
            .map_err(|error| std::io::Error::other(format!("serialize spill record: {error}")))?;
        let started_at = record.timing.start_time as i64;
        let conn = self.connection.lock().expect("spill connection poisoned");
        conn.execute(
            "INSERT OR REPLACE INTO spilled_records (id, started_at, payload) VALUES (?1, ?2, ?3)",
            rusqlite::params![record.id, started_at, payload],
        )
        .map_err(sqlite_io_error)?;
        Ok(())
    }

    /// Page a previously spilled record back into memory by id.
    pub fn get(&self, id: &str) -> std::io::Result<Option<TrafficRecord>> {
        let conn = self.connection.lock().expect("spill connection poisoned");
        let result = conn.query_row(
            "SELECT payload FROM spilled_records WHERE id = ?1",
            rusqlite::params![id],
            |row| row.get::<_, String>(0),
        );
        match result {
            Ok(payload) => {
                let record =
                    serde_json::from_str::<proxy::TrafficRecord>(&payload).map_err(|error| {
                        std::io::Error::other(format!("deserialize spill record: {error}"))
                    })?;
                Ok(Some(TrafficRecord::Proxy(Box::new(record))))
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(sqlite_io_error(error)),
        }
    }

    #[cfg(feature = "test-support")]
    pub(super) fn corrupt_test_payload(&self, id: &str) -> std::io::Result<()> {
        let conn = self
            .connection
            .lock()
            .map_err(|_| std::io::Error::other("test spill lock"))?;
        conn.execute(
            "UPDATE spilled_records SET payload = '{' WHERE id = ?1",
            rusqlite::params![id],
        )
        .map_err(sqlite_io_error)?;
        Ok(())
    }

    pub fn delete(&self, id: &str) -> std::io::Result<()> {
        let conn = self.connection.lock().expect("spill connection poisoned");
        conn.execute(
            "DELETE FROM spilled_records WHERE id = ?1",
            rusqlite::params![id],
        )
        .map_err(sqlite_io_error)?;
        Ok(())
    }

    pub fn clear(&self) -> std::io::Result<()> {
        let mut conn = self.connection.lock().expect("spill connection poisoned");
        let transaction = conn.transaction().map_err(sqlite_io_error)?;
        transaction
            .execute("DELETE FROM spilled_records", [])
            .map_err(std::io::Error::other)?;
        transaction.commit().map_err(sqlite_io_error)?;
        Ok(())
    }

    #[cfg(test)]
    pub fn count(&self) -> std::io::Result<usize> {
        let conn = self.connection.lock().expect("spill connection poisoned");
        conn.query_row("SELECT COUNT(*) FROM spilled_records", [], |row| {
            row.get::<_, i64>(0)
        })
        .map(|count| count as usize)
        .map_err(sqlite_io_error)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn inject_clear_failure(&self) -> std::io::Result<()> {
        let conn = self.connection.lock().expect("spill connection poisoned");
        conn.execute_batch(
            "CREATE TEMP TRIGGER fail_spill_clear BEFORE DELETE ON spilled_records
             BEGIN SELECT RAISE(ABORT, 'injected spill clear failure'); END;",
        )
        .map_err(sqlite_io_error)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn remove_clear_failure(&self) -> std::io::Result<()> {
        let conn = self.connection.lock().expect("spill connection poisoned");
        conn.execute_batch("DROP TRIGGER IF EXISTS fail_spill_clear;")
            .map_err(sqlite_io_error)
    }

    /// Enforce both the retention window and the row cap, deleting the oldest
    /// rows first.
    pub fn prune(&self) {
        let conn = self.connection.lock().expect("spill connection poisoned");
        if self.retention_days > 0 {
            let cutoff_ms = time::Timestamp::now().as_milliseconds()
                - (self.retention_days as i64) * 24 * 60 * 60 * 1000;
            if let Err(error) = conn.execute(
                "DELETE FROM spilled_records WHERE started_at < ?1",
                rusqlite::params![cutoff_ms],
            ) {
                tracing::warn!("spill retention prune failed: {error}");
            }
        }
        if self.max_records > 0 {
            if let Err(error) = conn.execute(
                "DELETE FROM spilled_records WHERE id IN (
                    SELECT id FROM spilled_records ORDER BY started_at DESC
                    LIMIT -1 OFFSET ?1
                )",
                rusqlite::params![self.max_records as i64],
            ) {
                tracing::warn!("spill count prune failed: {error}");
            }
        }
    }
}

/// Build a cold-tier summary for a proxy record about to be spilled.
pub fn cold_summary(record: &TrafficRecord) -> Option<TrafficListRecord> {
    match record {
        TrafficRecord::Proxy(_) => Some(TrafficListRecord::from_record(record)),
        // Capture/VPN raw packets are not spilled; they stay hot-only.
        TrafficRecord::Capture(_) | TrafficRecord::Vpn(_) => None,
    }
}

fn sqlite_io_error(error: rusqlite::Error) -> std::io::Error {
    std::io::Error::other(format!("spill sqlite: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::traffic::tests_support::proxy_record_with_body;

    fn temp_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "qianlier-spill-test-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn spill_round_trips_and_deletes() {
        let dir = temp_dir();
        let store = BodySpillStore::open(&dir, 100, 7).unwrap();
        let record = proxy_record_with_body("cold-1", 1024);
        let proxy = match &record {
            TrafficRecord::Proxy(record) => record.as_ref(),
            _ => unreachable!(),
        };
        assert!(store.get("cold-1").unwrap().is_none());
        store.put(proxy).unwrap();
        assert_eq!(store.count().unwrap(), 1);

        let loaded = store.get("cold-1").unwrap().expect("record paged back");
        let loaded_proxy = loaded.as_proxy().expect("proxy record");
        let body = loaded_proxy
            .response
            .as_ref()
            .and_then(|response| response.body.as_ref())
            .expect("response body");
        assert_eq!(body.size, 1024);

        store.delete("cold-1").unwrap();
        assert!(store.get("cold-1").unwrap().is_none());
    }

    #[test]
    fn spill_prunes_to_row_cap() {
        let dir = temp_dir();
        let store = BodySpillStore::open(&dir, 2, 7).unwrap();
        for index in 0..4 {
            let record = proxy_record_with_body(&format!("c{index}"), 8);
            if let TrafficRecord::Proxy(record) = &record {
                store.put(record).unwrap();
            }
        }
        // Reopen with the same cap so pruning runs against persisted rows.
        drop(store);
        let store = BodySpillStore::open(&dir, 2, 7).unwrap();
        assert_eq!(store.count().unwrap(), 2);
    }

    #[test]
    fn cold_summary_only_for_proxy_records() {
        let proxy = proxy_record_with_body("p1", 1);
        assert!(cold_summary(&proxy).is_some());
    }
}
