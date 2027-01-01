use crate::config::StorageConfig;
use crate::error::{ProxyError, ProxyResult};
use crate::record::{QueryOrderBy, QueryResult, TrafficQuery, TrafficRecord, TrafficSummary};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{
    Arc, OnceLock, Weak,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::Mutex;

static NEXT_RECORD_INSTANCE: AtomicU64 = AtomicU64::new(1);
static STORAGE_COORDINATORS: OnceLock<
    std::sync::Mutex<HashMap<std::path::PathBuf, Weak<IdentityCoordinator>>>,
> = OnceLock::new();

/// Opaque process-local identity for one logical record insertion.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct RecordInstance(u64);

impl RecordInstance {
    /// Whether this opaque identity was issued after `other` in this process.
    /// Used only to drop delayed publications after a same-ID replacement.
    pub fn is_newer_than(self, other: Self) -> bool {
        self.0 > other.0
    }
}

/// Internal persistence-to-publication envelope; it is deliberately not
/// serializable and carries the identity paired with the successful save.
#[derive(Clone, Debug)]
pub struct StoredTrafficRecord {
    pub record: TrafficRecord,
    pub instance: Option<RecordInstance>,
    pub dataset_generation: u64,
}

#[derive(Default)]
struct ActiveInstances {
    by_id: HashMap<String, RecordInstance>,
    awaiting_first_save: HashSet<String>,
}

struct IdentityCoordinator {
    active: Mutex<ActiveInstances>,
    // Serializes first-save admission and SQL writes with a dataset clear.
    // This lock is shared by every TrafficStorage for the same DB path.
    dataset_gate: Arc<Mutex<()>>,
    // Fixed stripes bound lock state independently from record count while
    // allowing unrelated IDs to proceed without one database-wide gate.
    stripes: Vec<Mutex<()>>,
}

impl IdentityCoordinator {
    fn new() -> Self {
        Self {
            active: Mutex::new(ActiveInstances::default()),
            dataset_gate: Arc::new(Mutex::new(())),
            stripes: (0..64).map(|_| Mutex::new(())).collect(),
        }
    }
}

pub struct TrafficStorage {
    config: StorageConfig,
    // `None` when storage is disabled: every write/read short-circuits and the
    // hot path does no JSON serialization or SQLite work (see memory-budget.md).
    connection: Option<Arc<Mutex<rusqlite::Connection>>>,
    // A per-ID stripe is held through identity check and SQLite work. The
    // registry guard is brief and never held with the connection; unrelated IDs
    // usually use different stripes. No guard crosses publish.
    identity_gate: Arc<IdentityCoordinator>,
    max_active_instances: usize,
}

impl TrafficStorage {
    /// Hold the shared dataset gate while a stamped record reserves its first
    /// identity and writes SQL. Clear uses the same gate to make generation
    /// advancement and identity invalidation one ordered boundary.
    pub async fn lock_dataset(&self) -> tokio::sync::OwnedMutexGuard<()> {
        self.identity_gate.dataset_gate.clone().lock_owned().await
    }

    /// Perform the fallible store clear before invalidating active record
    /// owners, under the same dataset gate. A failed clear keeps old owners
    /// valid so the operation can be retried against the intact dataset.
    /// Forward the commit receipt unchanged, including any cleanup warning.
    pub async fn clear_dataset<F, Fut, T, E>(&self, clear_store: F) -> Result<T, E>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, E>>,
    {
        let _dataset = self.lock_dataset().await;
        let receipt = clear_store().await?;
        self.invalidate_all_instances_locked().await;
        Ok(receipt)
    }

    #[doc(hidden)]
    pub async fn memory_for_tests(max_records: usize) -> Self {
        let mut connection = rusqlite::Connection::open_in_memory().expect("memory sqlite");
        Self::initialize_schema(&mut connection).expect("initialize memory schema");
        Self {
            config: StorageConfig {
                enabled: true,
                storage_path: std::path::PathBuf::new(),
                retention_days: 7,
                max_records,
            },
            connection: Some(Arc::new(Mutex::new(connection))),
            identity_gate: Arc::new(IdentityCoordinator::new()),
            max_active_instances: max_records.max(1),
        }
    }

    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub async fn install_deferred_annotation_commit_failure_for_tests(&self) -> ProxyResult<()> {
        let connection = self
            .connection
            .as_ref()
            .ok_or_else(|| ProxyError::StorageError("test storage is disabled".into()))?;
        connection.lock().await.execute_batch(
            "PRAGMA foreign_keys=ON;
             CREATE TABLE commit_parent(id INTEGER PRIMARY KEY);
             CREATE TABLE commit_child(parent_id INTEGER REFERENCES commit_parent(id) DEFERRABLE INITIALLY DEFERRED);
             CREATE TEMP TRIGGER violate_only_at_commit AFTER UPDATE OF notes, tags ON traffic_records
             BEGIN INSERT INTO commit_child(parent_id) VALUES(999); END;",
        ).map_err(|error| ProxyError::StorageError(error.to_string()))
    }

    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub async fn remove_deferred_annotation_commit_failure_for_tests(&self) -> ProxyResult<()> {
        let connection = self
            .connection
            .as_ref()
            .ok_or_else(|| ProxyError::StorageError("test storage is disabled".into()))?;
        connection.lock().await.execute_batch(
            "DROP TRIGGER violate_only_at_commit; DROP TABLE commit_child; DROP TABLE commit_parent;",
        ).map_err(|error| ProxyError::StorageError(error.to_string()))
    }

    #[cfg(test)]
    pub(crate) async fn reject_saves_for_tests(&self) {
        let connection = self.connection.as_ref().expect("enabled memory store");
        connection
            .lock()
            .await
            .execute_batch(
                "CREATE TEMP TRIGGER reject_save BEFORE INSERT ON traffic_records BEGIN SELECT RAISE(ABORT, 'controlled failure'); END;",
            )
            .expect("install in-memory save failure trigger");
    }

    #[cfg(test)]
    pub(crate) async fn allow_saves_for_tests(&self) {
        let connection = self.connection.as_ref().expect("enabled memory store");
        connection
            .lock()
            .await
            .execute_batch("DROP TRIGGER reject_save;")
            .expect("remove in-memory save failure trigger");
    }

    #[cfg(test)]
    pub(crate) async fn shared_memory_pair_for_tests(max_records: usize) -> (Self, Self) {
        use rusqlite::OpenFlags;
        let uri = format!(
            "file:qianlier-identity-test-{}-{}?mode=memory&cache=shared",
            std::process::id(),
            uuid::Uuid::new_v4()
        );
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_URI;
        let mut first =
            rusqlite::Connection::open_with_flags(&uri, flags).expect("first shared memory sqlite");
        Self::initialize_schema(&mut first).expect("initialize shared memory schema");
        let second = rusqlite::Connection::open_with_flags(&uri, flags)
            .expect("second shared memory sqlite");
        let coordinator = Arc::new(IdentityCoordinator::new());
        let config = StorageConfig {
            enabled: true,
            storage_path: std::path::PathBuf::new(),
            retention_days: 7,
            max_records,
        };
        let make_storage = |connection| Self {
            config: config.clone(),
            connection: Some(Arc::new(Mutex::new(connection))),
            identity_gate: coordinator.clone(),
            max_active_instances: max_records.max(1),
        };
        (make_storage(first), make_storage(second))
    }

    fn coordinator_for(path: &Path) -> ProxyResult<Arc<IdentityCoordinator>> {
        let coordinator_path = std::fs::canonicalize(path)
            .map_err(|error| ProxyError::StorageError(error.to_string()))?;
        let coordinators =
            STORAGE_COORDINATORS.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
        let mut coordinators = coordinators.lock().map_err(|_| {
            ProxyError::StorageError("storage identity coordinator poisoned".into())
        })?;
        coordinators.retain(|_, coordinator| coordinator.strong_count() > 0);
        if let Some(coordinator) = coordinators.get(&coordinator_path).and_then(Weak::upgrade) {
            return Ok(coordinator);
        }
        let coordinator = Arc::new(IdentityCoordinator::new());
        coordinators.insert(coordinator_path, Arc::downgrade(&coordinator));
        Ok(coordinator)
    }

    pub fn active_instance_capacity(&self) -> usize {
        self.max_active_instances
    }
    async fn lock_record(&self, id: &str) -> tokio::sync::MutexGuard<'_, ()> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        id.hash(&mut hasher);
        self.identity_gate.stripes[(hasher.finish() as usize) % self.identity_gate.stripes.len()]
            .lock()
            .await
    }
    async fn lock_all_records(&self) -> Vec<tokio::sync::MutexGuard<'_, ()>> {
        let mut guards = Vec::with_capacity(self.identity_gate.stripes.len());
        for stripe in &self.identity_gate.stripes {
            guards.push(stripe.lock().await);
        }
        guards
    }
    pub async fn new(config: StorageConfig) -> ProxyResult<Self> {
        let max_active_instances = config.max_records.max(1);
        if !config.enabled {
            return Ok(Self {
                config,
                connection: None,
                identity_gate: Arc::new(IdentityCoordinator::new()),
                max_active_instances,
            });
        }
        let db_path = config.storage_path.join(crate::constants::STORAGE_DB_NAME);
        let mut connection = Self::open_connection(&db_path)?;
        Self::initialize_schema(&mut connection)
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;
        let identity_gate = Self::coordinator_for(&db_path)?;

        Ok(Self {
            config,
            connection: Some(Arc::new(Mutex::new(connection))),
            identity_gate,
            max_active_instances,
        })
    }

    /// A disabled placeholder retained for API compatibility. Prefer
    /// `TrafficStorage::new(StorageConfig::default())`; both skip all work.
    pub async fn new_in_memory() -> ProxyResult<Self> {
        Self::new(StorageConfig::default()).await
    }

    fn open_connection(path: &Path) -> ProxyResult<rusqlite::Connection> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| ProxyError::StorageError(e.to_string()))?;
        }

        rusqlite::Connection::open(path).map_err(|e| ProxyError::StorageError(e.to_string()))
    }

    fn initialize_schema(conn: &mut rusqlite::Connection) -> rusqlite::Result<()> {
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS traffic_records (
                id TEXT PRIMARY KEY,
                method TEXT NOT NULL,
                uri TEXT NOT NULL,
                scheme TEXT,
                host TEXT,
                path TEXT NOT NULL,
                query TEXT,
                status_code INTEGER,
                status_text TEXT,
                content_type TEXT,
                request_content_length INTEGER,
                response_content_length INTEGER,
                start_time INTEGER NOT NULL,
                end_time INTEGER,
                duration_ms INTEGER,
                client_addr TEXT NOT NULL,
                server_addr TEXT NOT NULL,
                tls_enabled INTEGER NOT NULL DEFAULT 0,
                tls_version TEXT,
                http_version TEXT NOT NULL,
                request_headers TEXT,
                response_headers TEXT,
                request_body TEXT,
                response_body TEXT,
                tags TEXT,
                notes TEXT,
                device_id TEXT,
                device_name TEXT,
                connection_id TEXT,
                tunnel_type TEXT,
                inspection_mode TEXT,
                traffic_source TEXT NOT NULL DEFAULT 'proxy',
                created_at INTEGER NOT NULL DEFAULT (strftime('%s', 'now') * 1000)
            );
            "#,
        )?;

        // CREATE TABLE IF NOT EXISTS leaves older schemas untouched. Upgrade
        // both pre-tunnel and partial tunnel schemas before indexing them.
        let columns = tx
            .prepare("PRAGMA table_info(traffic_records)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (name, definition) in [
            ("network_timing", "TEXT"),
            ("device_id", "TEXT"),
            ("device_name", "TEXT"),
            ("connection_id", "TEXT"),
            ("tunnel_type", "TEXT"),
            ("inspection_mode", "TEXT"),
            ("traffic_source", "TEXT NOT NULL DEFAULT 'proxy'"),
        ] {
            if !columns
                .iter()
                .any(|column| column.eq_ignore_ascii_case(name))
            {
                tx.execute(
                    &format!("ALTER TABLE traffic_records ADD COLUMN {name} {definition}"),
                    [],
                )?;
            }
        }

        tx.execute_batch(
            r#"
            CREATE INDEX IF NOT EXISTS idx_traffic_start_time ON traffic_records(start_time);
            CREATE INDEX IF NOT EXISTS idx_traffic_method ON traffic_records(method);
            CREATE INDEX IF NOT EXISTS idx_traffic_host ON traffic_records(host);
            CREATE INDEX IF NOT EXISTS idx_traffic_status_code ON traffic_records(status_code);
            CREATE INDEX IF NOT EXISTS idx_traffic_path ON traffic_records(path);
            CREATE INDEX IF NOT EXISTS idx_traffic_device_id ON traffic_records(device_id);
            CREATE INDEX IF NOT EXISTS idx_traffic_connection_id ON traffic_records(connection_id);
            "#,
        )?;
        tx.commit()
    }

    pub async fn save(&self, record: &TrafficRecord) -> ProxyResult<()> {
        let _record = self.lock_record(&record.id).await;
        if self
            .identity_gate
            .active
            .lock()
            .await
            .by_id
            .contains_key(&record.id)
        {
            return Err(ProxyError::StorageError(
                "untracked save cannot replace an owned record".into(),
            ));
        }
        self.save_inner(record).await?;
        Ok(())
    }

    /// Save one logical insertion and associate its opaque identity with the
    /// SQL row in the same serialized operation. Callers retain the token for
    /// subsequent updates to that same logical record.
    pub async fn save_with_instance(
        &self,
        record: &TrafficRecord,
        instance: RecordInstance,
    ) -> ProxyResult<bool> {
        let _record = self.lock_record(&record.id).await;
        if self.connection.is_none() {
            return Ok(false);
        }
        let identities = self.identity_gate.active.lock().await;
        if identities.by_id.get(&record.id) != Some(&instance) {
            return Err(ProxyError::StorageError(
                "record instance was not reserved or is no longer active".into(),
            ));
        }
        let first_save = identities.awaiting_first_save.contains(&record.id);
        drop(identities);
        let preserve_existing_notes = !first_save
            && !record
                .timing
                .network
                .as_ref()
                .is_some_and(|network| network.finished_stream);
        let mut updated = record.clone();
        if preserve_existing_notes && let Some(notes) = self.read_notes_row(&record.id).await? {
            updated.metadata.notes = notes;
        }
        self.save_inner(&updated).await?;
        let mut identities = self.identity_gate.active.lock().await;
        identities.awaiting_first_save.remove(&record.id);
        Ok(true)
    }

    async fn read_notes_row(&self, id: &str) -> ProxyResult<Option<Option<String>>> {
        let Some(connection) = self.connection.as_ref() else {
            return Ok(None);
        };
        let connection = connection.lock().await;
        connection
            .query_row(
                "SELECT notes FROM traffic_records WHERE id=?1",
                [id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .map_err(|error| ProxyError::StorageError(error.to_string()))
    }

    fn remember_instance(
        identities: &mut ActiveInstances,
        id: &str,
        instance: RecordInstance,
        max_active_instances: usize,
    ) -> bool {
        if !identities.by_id.contains_key(id) && identities.by_id.len() >= max_active_instances {
            return false;
        }
        identities.by_id.insert(id.to_owned(), instance);
        true
    }

    pub fn new_record_instance() -> ProxyResult<RecordInstance> {
        let mut current = NEXT_RECORD_INSTANCE.load(Ordering::Relaxed);
        loop {
            let next = current.checked_add(1).ok_or_else(|| {
                ProxyError::StorageError("record instance identity exhausted".into())
            })?;
            match NEXT_RECORD_INSTANCE.compare_exchange_weak(
                current,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Ok(RecordInstance(current)),
                Err(observed) => current = observed,
            }
        }
    }

    /// Install the identity for a newly accepted logical record before its
    /// first SQL write. Repeating the same identity is the normal continuation
    /// path for one connection; a different process-unique token supersedes an
    /// older runtime's owner under the shared database coordinator.
    pub async fn reserve_record_instance(
        &self,
        id: &str,
        instance: RecordInstance,
    ) -> ProxyResult<bool> {
        let _record = self.lock_record(id).await;
        if self.connection.is_none() {
            return Ok(false);
        }
        let mut identities = self.identity_gate.active.lock().await;
        if identities.by_id.get(id) == Some(&instance) {
            return Ok(true);
        }
        let reserved =
            Self::remember_instance(&mut identities, id, instance, self.max_active_instances);
        if reserved {
            identities.awaiting_first_save.insert(id.to_owned());
        }
        Ok(reserved)
    }

    /// Atomically update stored annotation fields and the owning session record.
    /// The per-record stripe serializes replacement/deletion for this ID. The
    /// SQLite transaction is kept open only across a synchronous commit callback;
    /// callers must use a non-blocking Store lock so no await occurs while either
    /// database or Store state is locked. If Store validation fails, SQLite rolls
    /// back before the stripe is released.
    pub async fn update_annotations_for_instance_with_commit<T, F, R>(
        &self,
        id: &str,
        instance: RecordInstance,
        tags: Option<&[String]>,
        notes: Option<Option<&str>>,
        commit_store: F,
    ) -> ProxyResult<T>
    where
        F: FnOnce() -> ProxyResult<(T, R)>,
        R: FnOnce() -> ProxyResult<()>,
    {
        let _record = self.lock_record(id).await;
        let Some(connection) = self.connection.as_ref() else {
            let (value, rollback) = commit_store()?;
            drop(rollback);
            return Ok(value);
        };
        {
            let identities = self.identity_gate.active.lock().await;
            if identities.by_id.get(id) != Some(&instance) {
                return Err(ProxyError::StorageError(
                    "record instance is no longer active".into(),
                ));
            }
            if identities.awaiting_first_save.contains(id) {
                return Err(ProxyError::StorageError(
                    "record instance has no successful SQL save".into(),
                ));
            }
        }

        let tags_json = tags
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| ProxyError::SerializationError(error.to_string()))?;
        let note_value = notes.flatten();
        // There is no await after acquiring this connection guard. The
        // synchronous callback uses try_lock on TrafficStore and returns a
        // rollback closure that retains that guard until SQLite commit finishes.
        let mut connection = connection.lock().await;
        let tx = connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|error| ProxyError::StorageError(error.to_string()))?;
        let prior = tx
            .query_row(
                "SELECT tags, notes FROM traffic_records WHERE id=?1",
                [id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?)),
            )
            .optional()
            .map_err(|error| ProxyError::StorageError(error.to_string()))?;
        let Some((_prior_tags, _prior_notes)) = prior else {
            return Err(ProxyError::StorageError(
                "active record row is missing".into(),
            ));
        };
        let changed = tx
            .execute(
                "UPDATE traffic_records SET tags=CASE WHEN ?1 THEN ?2 ELSE tags END, notes=CASE WHEN ?3 THEN ?4 ELSE notes END WHERE id=?5",
                rusqlite::params![tags.is_some(), tags_json.unwrap_or_default(), notes.is_some(), note_value, id],
            )
            .map_err(|error| ProxyError::StorageError(error.to_string()))?;
        if changed == 0 {
            return Err(ProxyError::StorageError(
                "active record row is missing".into(),
            ));
        }

        let (value, rollback_store) = commit_store()?;
        match tx.commit() {
            Ok(()) => {
                drop(rollback_store);
                Ok(value)
            }
            Err(error) => {
                rollback_store()?;
                Err(ProxyError::StorageError(error.to_string()))
            }
        }
    }

    /// Persist notes and require the active instance plus a successful first
    /// save. The `false` result remains reserved for disabled storage.
    pub async fn update_notes_for_instance(
        &self,
        id: &str,
        instance: RecordInstance,
        notes: Option<&str>,
    ) -> ProxyResult<bool> {
        if self.connection.is_none() {
            return Ok(false);
        }
        self.update_annotations_for_instance_with_commit(id, instance, None, Some(notes), || {
            Ok((true, || Ok(())))
        })
        .await
    }

    /// Persist tags through the same identity-checked transaction as notes.
    pub async fn update_tags_for_instance(
        &self,
        id: &str,
        instance: RecordInstance,
        tags: &[String],
    ) -> ProxyResult<bool> {
        if self.connection.is_none() {
            return Ok(false);
        }
        self.update_annotations_for_instance_with_commit(id, instance, Some(tags), None, || {
            Ok((true, || Ok(())))
        })
        .await
    }

    async fn save_inner(&self, record: &TrafficRecord) -> ProxyResult<()> {
        let Some(conn) = self.connection.as_ref() else {
            return Ok(());
        };
        let conn = conn.lock().await;

        if record
            .timing
            .network
            .as_ref()
            .is_some_and(|n| n.finished_stream)
        {
            // Do not resurrect a pruned/cleared row or overwrite edits.
            let network = serde_json::to_string(&record.timing.network)
                .map_err(|e| ProxyError::SerializationError(e.to_string()))?;
            conn.execute("UPDATE traffic_records SET network_timing=?1,end_time=?2,duration_ms=?3 WHERE id=?4",
                rusqlite::params![network,record.timing.end_time,record.timing.total_duration_ms,record.id])
                .map_err(|e|ProxyError::StorageError(e.to_string()))?;
            return Ok(());
        }
        let request_headers = serde_json::to_string(&record.request.headers)
            .map_err(|e| ProxyError::SerializationError(e.to_string()))?;

        let response_headers = record
            .response
            .as_ref()
            .map(|r| serde_json::to_string(&r.headers))
            .transpose()
            .map_err(|e| ProxyError::SerializationError(e.to_string()))?;

        let request_body = record
            .request
            .body
            .as_ref()
            .map(|b| serde_json::to_string(b))
            .transpose()
            .map_err(|e| ProxyError::SerializationError(e.to_string()))?;

        let response_body = record
            .response
            .as_ref()
            .and_then(|r| r.body.as_ref())
            .map(|b| serde_json::to_string(b))
            .transpose()
            .map_err(|e| ProxyError::SerializationError(e.to_string()))?;

        let tags = serde_json::to_string(&record.metadata.tags)
            .map_err(|e| ProxyError::SerializationError(e.to_string()))?;

        conn.execute(
            r#"
            INSERT OR REPLACE INTO traffic_records (
                id, method, uri, scheme, host, path, query,
                status_code, status_text, content_type,
                request_content_length, response_content_length,
                start_time, end_time, duration_ms,
                client_addr, server_addr, tls_enabled, tls_version, http_version,
                request_headers, response_headers, request_body, response_body,
                tags, notes, device_id, device_name, connection_id, tunnel_type,
                inspection_mode, traffic_source, network_timing
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10,
                ?11, ?12,
                ?13, ?14, ?15,
                ?16, ?17, ?18, ?19, ?20,
                ?21, ?22, ?23, ?24,
                ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?33
            )
            "#,
            rusqlite::params![
                record.id,
                record.request.method,
                record.request.uri,
                record.request.scheme,
                record.request.host,
                record.request.path,
                record.request.query,
                record.response.as_ref().map(|r| r.status_code as i32),
                record.response.as_ref().map(|r| &r.status_text),
                record
                    .response
                    .as_ref()
                    .and_then(|r| r.content_type.as_ref()),
                record.request.content_length.map(|v| v as i64),
                record
                    .response
                    .as_ref()
                    .and_then(|r| r.content_length.map(|v| v as i64)),
                record.timing.start_time as i64,
                record.timing.end_time.map(|v| v as i64),
                record.timing.total_duration_ms.map(|v| v as i64),
                record.metadata.client_addr,
                record.metadata.server_addr,
                record.metadata.tls_enabled as i32,
                record.metadata.tls_version,
                record.metadata.http_version,
                request_headers,
                response_headers,
                request_body,
                response_body,
                tags,
                record.metadata.notes,
                record.metadata.device_id,
                record.metadata.device_name,
                record.metadata.connection_id,
                record
                    .metadata
                    .tunnel_type
                    .map(|t| serde_json::to_string(&t).unwrap_or_default()),
                record
                    .metadata
                    .inspection_mode
                    .map(|mode| serde_json::to_string(&mode).unwrap_or_default()),
                serde_json::to_string(&record.metadata.source).unwrap_or_default(),
                record
                    .timing
                    .network
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(|e| ProxyError::SerializationError(e.to_string()))?,
            ],
        )
        .map_err(|e| ProxyError::StorageError(e.to_string()))?;

        Ok(())
    }

    pub async fn get(&self, id: &str) -> ProxyResult<Option<TrafficRecord>> {
        let Some(conn) = self.connection.as_ref() else {
            return Ok(None);
        };
        let conn = conn.lock().await;

        let mut stmt = conn
            .prepare(
                r#"
                SELECT
                    id, method, uri, scheme, host, path, query,
                    status_code, status_text, content_type,
                    request_content_length, response_content_length,
                    start_time, end_time, duration_ms,
                    client_addr, server_addr, tls_enabled, tls_version, http_version,
                    request_headers, response_headers, request_body, response_body,
                    tags, notes, device_id, device_name, connection_id, tunnel_type,
                    inspection_mode, traffic_source, network_timing
                FROM traffic_records
                WHERE id = ?1
                "#,
            )
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;

        let result = stmt
            .query_row([id], |row| Self::row_to_record(row))
            .optional()
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;

        Ok(result)
    }

    pub async fn query(&self, query: &TrafficQuery) -> ProxyResult<QueryResult> {
        let Some(conn) = self.connection.as_ref() else {
            return Ok(QueryResult {
                records: Vec::new(),
                total_count: 0,
                query: query.clone(),
            });
        };
        let conn = conn.lock().await;

        let (where_clause, params) = Self::build_where_clause(query);
        let order_clause = Self::build_order_clause(query);
        let limit_clause = Self::build_limit_clause(query);

        let count_sql = format!("SELECT COUNT(*) FROM traffic_records {}", where_clause);

        let total_count: usize = {
            let mut stmt = conn
                .prepare(&count_sql)
                .map_err(|e| ProxyError::StorageError(e.to_string()))?;
            stmt.query_row(rusqlite::params_from_iter(params.iter()), |row| row.get(0))
                .map_err(|e| ProxyError::StorageError(e.to_string()))?
        };

        let select_sql = format!(
            r#"
            SELECT
                id, method, host, path, status_code, content_type,
                request_content_length, response_content_length,
                duration_ms, start_time, tls_enabled, tags
            FROM traffic_records
            {} {} {}
            "#,
            where_clause, order_clause, limit_clause
        );

        let mut stmt = conn
            .prepare(&select_sql)
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;

        let records = stmt
            .query_map(rusqlite::params_from_iter(params.iter()), |row| {
                Self::row_to_summary(row)
            })
            .map_err(|e| ProxyError::StorageError(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;

        Ok(QueryResult {
            records,
            total_count,
            query: query.clone(),
        })
    }

    pub async fn query_by_time_range(
        &self,
        start_time: u64,
        end_time: u64,
    ) -> ProxyResult<Vec<TrafficSummary>> {
        let query = TrafficQuery::builder()
            .time_range(start_time, end_time)
            .build();
        let result = self.query(&query).await?;
        Ok(result.records)
    }

    pub async fn delete(&self, id: &str) -> ProxyResult<bool> {
        let _record = self.lock_record(id).await;
        let Some(conn) = self.connection.as_ref() else {
            return Ok(false);
        };
        let conn = conn.lock().await;

        let affected = conn
            .execute("DELETE FROM traffic_records WHERE id = ?1", [id])
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;

        let mut identities = self.identity_gate.active.lock().await;
        identities.by_id.remove(id);
        identities.awaiting_first_save.remove(id);
        Ok(affected > 0)
    }

    pub async fn delete_before(&self, timestamp: u64) -> ProxyResult<usize> {
        let _records = self.lock_all_records().await;
        let Some(conn) = self.connection.as_ref() else {
            return Ok(0);
        };
        let conn = conn.lock().await;

        let tracked_ids: Vec<String> = self
            .identity_gate
            .active
            .lock()
            .await
            .by_id
            .keys()
            .cloned()
            .collect();
        let mut retired_ids = Vec::new();
        for id in tracked_ids {
            let start_time = conn
                .query_row(
                    "SELECT start_time FROM traffic_records WHERE id=?1",
                    [&id],
                    |row| row.get::<_, i64>(0),
                )
                .optional()
                .map_err(|error| ProxyError::StorageError(error.to_string()))?;
            if start_time.is_some_and(|start_time| start_time < timestamp as i64) {
                retired_ids.push(id);
            }
        }

        let affected = conn
            .execute(
                "DELETE FROM traffic_records WHERE start_time < ?1",
                [timestamp as i64],
            )
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;

        let mut identities = self.identity_gate.active.lock().await;
        for id in retired_ids {
            identities.by_id.remove(&id);
            identities.awaiting_first_save.remove(&id);
        }
        Ok(affected)
    }

    /// Revoke all process-local owners without deleting persisted rows. Used
    /// when the visible traffic dataset is cleared so editors from its prior
    /// generation cannot still write notes by a retained database ID.
    pub async fn invalidate_all_instances(&self) {
        let _dataset = self.lock_dataset().await;
        self.invalidate_all_instances_locked().await;
    }

    async fn invalidate_all_instances_locked(&self) {
        let _records = self.lock_all_records().await;
        let mut identities = self.identity_gate.active.lock().await;
        identities.by_id.clear();
        identities.awaiting_first_save.clear();
    }

    pub async fn cleanup_old_records(&self) -> ProxyResult<usize> {
        let retention_ms = self.config.retention_days as u64 * 24 * 60 * 60 * 1000;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let cutoff = now.saturating_sub(retention_ms);

        self.delete_before(cutoff).await
    }

    pub async fn count(&self) -> ProxyResult<usize> {
        let Some(conn) = self.connection.as_ref() else {
            return Ok(0);
        };
        let conn = conn.lock().await;

        let count: usize = conn
            .query_row("SELECT COUNT(*) FROM traffic_records", [], |row| row.get(0))
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;

        Ok(count)
    }

    pub async fn clear(&self) -> ProxyResult<()> {
        let _records = self.lock_all_records().await;
        let Some(conn) = self.connection.as_ref() else {
            return Ok(());
        };
        let conn = conn.lock().await;

        conn.execute("DELETE FROM traffic_records", [])
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;

        let mut identities = self.identity_gate.active.lock().await;
        identities.by_id.clear();
        identities.awaiting_first_save.clear();

        Ok(())
    }

    fn build_where_clause(query: &TrafficQuery) -> (String, Vec<String>) {
        let mut conditions = Vec::new();
        let mut params = Vec::new();

        if let Some(start) = query.start_time {
            conditions.push(format!("start_time >= ?{}", params.len() + 1));
            params.push(start.to_string());
        }

        if let Some(end) = query.end_time {
            conditions.push(format!("start_time <= ?{}", params.len() + 1));
            params.push(end.to_string());
        }

        if let Some(ref method) = query.method {
            conditions.push(format!("method = ?{}", params.len() + 1));
            params.push(method.clone());
        }

        if let Some(ref host) = query.host {
            conditions.push(format!("host LIKE ?{}", params.len() + 1));
            params.push(format!("%{}%", host));
        }

        if let Some(ref pattern) = query.path_pattern {
            conditions.push(format!("path LIKE ?{}", params.len() + 1));
            params.push(format!("%{}%", pattern));
        }

        if let Some(code) = query.status_code {
            conditions.push(format!("status_code = ?{}", params.len() + 1));
            params.push(code.to_string());
        }

        if let Some((min, max)) = query.status_code_range {
            conditions.push(format!(
                "status_code >= ?{} AND status_code <= ?{}",
                params.len() + 1,
                params.len() + 2
            ));
            params.push(min.to_string());
            params.push(max.to_string());
        }

        if let Some(ref content_type) = query.content_type {
            conditions.push(format!("content_type LIKE ?{}", params.len() + 1));
            params.push(format!("%{}%", content_type));
        }

        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };

        (where_clause, params)
    }

    fn build_order_clause(query: &TrafficQuery) -> String {
        match query.order_by {
            Some(QueryOrderBy::StartTimeAsc) => "ORDER BY start_time ASC".to_string(),
            Some(QueryOrderBy::StartTimeDesc) => "ORDER BY start_time DESC".to_string(),
            Some(QueryOrderBy::DurationAsc) => "ORDER BY duration_ms ASC NULLS LAST".to_string(),
            Some(QueryOrderBy::DurationDesc) => "ORDER BY duration_ms DESC NULLS LAST".to_string(),
            None => "ORDER BY start_time DESC".to_string(),
        }
    }

    fn build_limit_clause(query: &TrafficQuery) -> String {
        let limit = query.limit.unwrap_or(100);
        let offset = query.offset.unwrap_or(0);
        format!("LIMIT {} OFFSET {}", limit, offset)
    }

    fn row_to_record(row: &rusqlite::Row) -> rusqlite::Result<TrafficRecord> {
        use crate::record::*;
        use std::collections::HashMap;

        let id: String = row.get(0)?;
        let method: String = row.get(1)?;
        let uri: String = row.get(2)?;
        let scheme: Option<String> = row.get(3)?;
        let host: Option<String> = row.get(4)?;
        let path: String = row.get(5)?;
        let query_str: Option<String> = row.get(6)?;
        let status_code: Option<i32> = row.get(7)?;
        let status_text: Option<String> = row.get(8)?;
        let content_type: Option<String> = row.get(9)?;
        let request_content_length: Option<i64> = row.get(10)?;
        let response_content_length: Option<i64> = row.get(11)?;
        let start_time: i64 = row.get(12)?;
        let end_time: Option<i64> = row.get(13)?;
        let duration_ms: Option<i64> = row.get(14)?;
        let client_addr: String = row.get(15)?;
        let server_addr: String = row.get(16)?;
        let tls_enabled: i32 = row.get(17)?;
        let tls_version: Option<String> = row.get(18)?;
        let http_version: String = row.get(19)?;
        let request_headers_json: String = row.get(20)?;
        let response_headers_json: Option<String> = row.get(21)?;
        let request_body_json: Option<String> = row.get(22)?;
        let response_body_json: Option<String> = row.get(23)?;
        let tags_json: String = row.get(24)?;
        let notes: Option<String> = row.get(25)?;
        let device_id: Option<String> = row.get(26).ok();
        let device_name: Option<String> = row.get(27).ok();
        let connection_id: Option<String> = row.get(28).ok();
        let tunnel_type_json: Option<String> = row.get(29).ok();
        let inspection_mode_json: Option<String> = row.get(30).ok();
        let traffic_source_json: Option<String> = row.get(31).ok();

        let tunnel_type = tunnel_type_json.and_then(|j| serde_json::from_str(&j).ok());
        let inspection_mode = inspection_mode_json.and_then(|j| serde_json::from_str(&j).ok());
        let source = traffic_source_json
            .and_then(|j| serde_json::from_str::<TrafficSource>(&j).ok())
            .unwrap_or(TrafficSource::Proxy);

        let request_headers: HashMap<String, Vec<String>> =
            serde_json::from_str(&request_headers_json).unwrap_or_default();

        let request_body: Option<BodyRecord> =
            request_body_json.and_then(|json| serde_json::from_str(&json).ok());

        let request = RequestRecord {
            method,
            uri,
            scheme,
            host,
            path,
            query: query_str,
            headers: request_headers,
            body: request_body,
            content_type: None,
            content_length: request_content_length.map(|v| v as u64),
        };

        let response = status_code.map(|code| {
            let response_headers: HashMap<String, Vec<String>> = response_headers_json
                .and_then(|json| serde_json::from_str(&json).ok())
                .unwrap_or_default();

            let response_body: Option<BodyRecord> =
                response_body_json.and_then(|json| serde_json::from_str(&json).ok());

            ResponseRecord {
                status_code: code as u16,
                status_text: status_text.unwrap_or_else(|| "Unknown".to_string()),
                headers: response_headers,
                body: response_body,
                content_type,
                content_length: response_content_length.map(|v| v as u64),
                body_omitted: false,
            }
        });

        let timing = TimingRecord {
            network: row
                .get::<_, Option<String>>("network_timing")?
                .map(|s| serde_json::from_str(&s))
                .transpose()
                .map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        32,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?,
            start_time: start_time as u64,
            dns_end: None,
            connect_end: None,
            tls_end: None,
            request_time: None,
            ttfb: None,
            response_time: None,
            end_time: end_time.map(|v| v as u64),
            total_duration_ms: duration_ms.map(|v| v as u64),
        };

        let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();

        // Persisted rows predate the dedicated `replay_of` column; the link
        // lives in the `replay-source:<id>` tag, so restore it on read.
        let replay_of = tags
            .iter()
            .find_map(|tag| tag.strip_prefix("replay-source:"))
            .map(str::to_string);

        let metadata = MetadataRecord {
            source,
            client_addr,
            server_addr,
            tls_enabled: tls_enabled != 0,
            tls_version,
            cipher_suite: None,
            http_version,
            tags,
            notes,
            device_id,
            device_name,
            connection_id,
            tunnel_type,
            inspection_mode,
            replay_of,
            // The persistence schema predates per-connection app attribution.
            source_app: None,
        };

        Ok(TrafficRecord {
            id,
            request,
            response,
            timing,
            metadata,
            ws_frame: None,
            ws_frames: Vec::new(),
        })
    }

    fn row_to_summary(row: &rusqlite::Row) -> rusqlite::Result<TrafficSummary> {
        let tags_json: String = row.get(11)?;
        let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();

        Ok(TrafficSummary {
            id: row.get(0)?,
            method: row.get(1)?,
            host: row.get(2)?,
            path: row.get(3)?,
            status_code: row.get::<_, Option<i32>>(4)?.map(|v| v as u16),
            content_type: row.get(5)?,
            request_size: row.get::<_, Option<i64>>(6)?.map(|v| v as u64),
            response_size: row.get::<_, Option<i64>>(7)?.map(|v| v as u64),
            duration_ms: row.get::<_, Option<i64>>(8)?.map(|v| v as u64),
            start_time: row.get::<_, i64>(9)? as u64,
            tls_enabled: row.get::<_, i32>(10)? != 0,
            tags,
        })
    }
}

pub trait ResultExt<T> {
    fn optional(self) -> Result<Option<T>, rusqlite::Error>;
}

impl<T> ResultExt<T> for Result<T, rusqlite::Error> {
    fn optional(self) -> Result<Option<T>, rusqlite::Error> {
        match self {
            Ok(val) => Ok(Some(val)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::RequestRecord;
    use std::collections::HashMap;

    async fn create_memory_storage(max_records: usize) -> TrafficStorage {
        TrafficStorage::memory_for_tests(max_records).await
    }

    async fn create_test_storage() -> TrafficStorage {
        // Tests exercise the real SQLite path, so storage must be enabled with
        // an isolated temp directory (the default config is disabled).
        let dir = std::env::temp_dir().join(format!(
            "qianlier-storage-test-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let config = StorageConfig {
            enabled: true,
            storage_path: dir,
            retention_days: 7,
            max_records: 10_000,
        };
        TrafficStorage::new(config)
            .await
            .expect("storage creation should succeed")
    }

    fn create_test_record() -> TrafficRecord {
        let request = RequestRecord {
            method: "GET".to_string(),
            uri: "https://example.com/api/test".to_string(),
            scheme: Some("https".to_string()),
            host: Some("example.com".to_string()),
            path: "/api/test".to_string(),
            query: Some("foo=bar".to_string()),
            headers: HashMap::new(),
            body: None,
            content_type: Some("application/json".to_string()),
            content_length: Some(100),
        };

        TrafficRecord::new(
            request,
            "127.0.0.1:12345".parse().expect("valid addr"),
            "0.0.0.0:8080".parse().expect("valid addr"),
        )
    }

    #[tokio::test]
    async fn test_save_and_get() {
        let storage = create_test_storage().await;
        let record = create_test_record();
        let id = record.id.clone();

        storage.save(&record).await.expect("save should succeed");

        let retrieved = storage.get(&id).await.expect("get should succeed");
        assert!(retrieved.is_some());

        let retrieved = retrieved.expect("record should exist");
        assert_eq!(retrieved.id, id);
        assert_eq!(retrieved.request.method, "GET");
        assert_eq!(retrieved.request.host, Some("example.com".to_string()));
    }

    #[tokio::test]
    async fn failed_dataset_clear_preserves_record_owner_and_sql_history() {
        const SAVED_NOTE: &str = "retained after failure";

        async fn assert_history(
            storage: &TrafficStorage,
            original: &TrafficRecord,
            expected_owner: Option<RecordInstance>,
        ) {
            assert_eq!(storage.count().await.expect("count historical SQL rows"), 1);
            let row = storage
                .get(&original.id)
                .await
                .expect("read historical SQL row")
                .expect("historical SQL row remains present");
            assert_eq!(row.id, original.id);
            assert_eq!(row.request.uri, original.request.uri);
            assert_eq!(row.metadata.notes.as_deref(), Some(SAVED_NOTE));

            // Ownership is process-local and is not restored from the SQL row.
            let active = storage.identity_gate.active.lock().await;
            assert_eq!(active.by_id.get(&original.id).copied(), expected_owner);
        }

        let storage = create_memory_storage(8).await;
        let record = create_test_record();
        let id = record.id.clone();
        let instance = TrafficStorage::new_record_instance().expect("record identity");
        assert!(
            storage
                .reserve_record_instance(&id, instance)
                .await
                .expect("reserve record identity")
        );
        storage
            .save_with_instance(&record, instance)
            .await
            .expect("save historical SQL row");

        let failed = storage
            .clear_dataset(|| async { Err::<(), _>("synthetic clear failure") })
            .await;
        assert_eq!(failed, Err("synthetic clear failure"));
        assert!(
            storage
                .update_notes_for_instance(&id, instance, Some(SAVED_NOTE))
                .await
                .expect("active record identity survives failed clear")
        );
        assert_history(&storage, &record, Some(instance)).await;

        storage
            .clear_dataset(|| async { Ok::<(), ()>(()) })
            .await
            .expect("retry dataset clear");
        let stale_owner_result = storage
            .update_notes_for_instance(&id, instance, Some("stale after success"))
            .await;
        assert!(matches!(
            stale_owner_result,
            Err(ProxyError::StorageError(ref message))
                if message == "record instance is no longer active"
        ));
        assert_history(&storage, &record, None).await;
    }

    #[tokio::test]
    async fn deferred_foreign_key_commit_failure_rolls_back_sql_store_and_allows_same_token_retry()
    {
        use std::sync::{
            Arc, Mutex as StdMutex,
            atomic::{AtomicUsize, Ordering},
        };

        let storage = create_memory_storage(8).await;
        let mut record = create_test_record();
        let id = record.id.clone();
        record.metadata.tags = vec!["before".into()];
        record.metadata.notes = Some("before note".into());
        let instance = TrafficStorage::new_record_instance().expect("instance");
        assert!(
            storage
                .reserve_record_instance(&id, instance)
                .await
                .expect("reserve")
        );
        storage
            .save_with_instance(&record, instance)
            .await
            .expect("initial save");

        {
            let connection = storage.connection.as_ref().expect("enabled").lock().await;
            connection.execute_batch(
                "PRAGMA foreign_keys=ON;
                 CREATE TABLE commit_parent(id INTEGER PRIMARY KEY);
                 CREATE TABLE commit_child(parent_id INTEGER REFERENCES commit_parent(id) DEFERRABLE INITIALLY DEFERRED);
                 CREATE TEMP TRIGGER violate_only_at_commit AFTER UPDATE OF notes ON traffic_records
                 BEGIN INSERT INTO commit_child(parent_id) VALUES(999); END;",
            ).expect("install deferred commit failure");
        }

        let state = Arc::new(StdMutex::new((
            vec!["before".to_string()],
            Some("before note".to_string()),
        )));
        let callback_count = Arc::new(AtomicUsize::new(0));
        let rollback_count = Arc::new(AtomicUsize::new(0));
        let next_tags = vec!["after".to_string()];
        let next_note = "after note".to_string();
        let callback_tags = next_tags.clone();
        let callback_note = next_note.clone();
        let result = storage
            .update_annotations_for_instance_with_commit(
                &id,
                instance,
                Some(&next_tags),
                Some(Some(&next_note)),
                {
                    let state = Arc::clone(&state);
                    let callback_count = Arc::clone(&callback_count);
                    let rollback_count = Arc::clone(&rollback_count);
                    move || {
                        callback_count.fetch_add(1, Ordering::SeqCst);
                        let prior = std::mem::replace(
                            &mut *state.lock().expect("store state"),
                            (callback_tags, Some(callback_note)),
                        );
                        Ok(((), move || {
                            rollback_count.fetch_add(1, Ordering::SeqCst);
                            *state.lock().expect("store state rollback") = prior;
                            Ok(())
                        }))
                    }
                },
            )
            .await;
        let commit_error = result.expect_err("deferred foreign key must fail COMMIT");
        assert!(
            commit_error
                .to_string()
                .to_ascii_lowercase()
                .contains("foreign key constraint failed"),
            "expected a deferred COMMIT constraint error, got {commit_error}"
        );
        assert_eq!(
            callback_count.load(Ordering::SeqCst),
            1,
            "UPDATE and Store callback completed before COMMIT"
        );
        assert_eq!(
            rollback_count.load(Ordering::SeqCst),
            1,
            "commit error invokes the Store rollback closure"
        );
        assert_eq!(
            *state.lock().expect("read Store state"),
            (vec!["before".into()], Some("before note".into()))
        );
        let persisted = storage
            .get(&id)
            .await
            .expect("read after failed commit")
            .expect("row remains");
        assert_eq!(persisted.metadata.tags, vec!["before"]);
        assert_eq!(persisted.metadata.notes.as_deref(), Some("before note"));

        {
            let connection = storage.connection.as_ref().expect("enabled").lock().await;
            connection
                .execute_batch("DROP TRIGGER violate_only_at_commit;")
                .expect("remove deferred failure");
        }
        let retry_tags = vec!["after".to_string()];
        let retry_note = "after note".to_string();
        let retry_callback_tags = retry_tags.clone();
        let retry_callback_note = retry_note.clone();
        storage
            .update_annotations_for_instance_with_commit(
                &id,
                instance,
                Some(&retry_tags),
                Some(Some(&retry_note)),
                {
                    let state = Arc::clone(&state);
                    move || {
                        let prior = std::mem::replace(
                            &mut *state.lock().expect("store state retry"),
                            (retry_callback_tags, Some(retry_callback_note)),
                        );
                        Ok(((), move || {
                            *state.lock().expect("Store retry rollback") = prior;
                            Ok(())
                        }))
                    }
                },
            )
            .await
            .expect("same token retry commits");
        let persisted = storage
            .get(&id)
            .await
            .expect("read after retry")
            .expect("row remains");
        assert_eq!(persisted.metadata.tags, vec!["after"]);
        assert_eq!(persisted.metadata.notes.as_deref(), Some("after note"));
        assert_eq!(
            *state.lock().expect("read Store after retry"),
            (vec!["after".into()], Some("after note".into()))
        );
    }

    #[tokio::test]
    async fn update_trigger_failure_does_not_reach_store_callback_and_same_token_retry_succeeds() {
        use std::sync::{
            Arc, Mutex as StdMutex,
            atomic::{AtomicUsize, Ordering},
        };

        let storage = create_memory_storage(8).await;
        let mut record = create_test_record();
        let id = record.id.clone();
        record.metadata.notes = Some("before note".into());
        let instance = TrafficStorage::new_record_instance().expect("instance");
        assert!(
            storage
                .reserve_record_instance(&id, instance)
                .await
                .expect("reserve")
        );
        storage
            .save_with_instance(&record, instance)
            .await
            .expect("initial save");
        {
            let connection = storage.connection.as_ref().expect("enabled").lock().await;
            connection.execute_batch(
                "CREATE TEMP TRIGGER reject_note_update BEFORE UPDATE OF notes ON traffic_records
                 BEGIN SELECT RAISE(ABORT, 'controlled UPDATE failure'); END;",
            ).expect("install update failure");
        }

        let state = Arc::new(StdMutex::new(Some("before note".to_string())));
        let callback_count = Arc::new(AtomicUsize::new(0));
        let update_note = "after note".to_string();
        let callback_note = update_note.clone();
        let failed = storage
            .update_annotations_for_instance_with_commit(
                &id,
                instance,
                None,
                Some(Some(&update_note)),
                {
                    let state = Arc::clone(&state);
                    let callback_count = Arc::clone(&callback_count);
                    move || {
                        callback_count.fetch_add(1, Ordering::SeqCst);
                        let prior = std::mem::replace(
                            &mut *state.lock().expect("store state"),
                            Some(callback_note),
                        );
                        Ok(((), move || {
                            *state.lock().expect("rollback") = prior;
                            Ok(())
                        }))
                    }
                },
            )
            .await;
        let update_error = failed.expect_err("BEFORE trigger aborts UPDATE");
        assert!(
            update_error
                .to_string()
                .contains("controlled UPDATE failure"),
            "expected a controlled UPDATE error, got {update_error}"
        );
        assert_eq!(
            callback_count.load(Ordering::SeqCst),
            0,
            "failed UPDATE never enters Store callback"
        );
        assert_eq!(
            state.lock().expect("read Store").as_deref(),
            Some("before note")
        );
        let persisted = storage
            .get(&id)
            .await
            .expect("read after failed UPDATE")
            .expect("row remains");
        assert_eq!(persisted.metadata.notes.as_deref(), Some("before note"));

        {
            let connection = storage.connection.as_ref().expect("enabled").lock().await;
            connection
                .execute_batch("DROP TRIGGER reject_note_update;")
                .expect("remove update failure");
        }
        let retry_note = "after note".to_string();
        let retry_callback_note = retry_note.clone();
        storage
            .update_annotations_for_instance_with_commit(
                &id,
                instance,
                None,
                Some(Some(&retry_note)),
                {
                    let state = Arc::clone(&state);
                    move || {
                        let prior = std::mem::replace(
                            &mut *state.lock().expect("retry Store"),
                            Some(retry_callback_note),
                        );
                        Ok(((), move || {
                            *state.lock().expect("retry rollback") = prior;
                            Ok(())
                        }))
                    }
                },
            )
            .await
            .expect("same token retry commits");
        let persisted = storage
            .get(&id)
            .await
            .expect("read after retry")
            .expect("row remains");
        assert_eq!(persisted.metadata.notes.as_deref(), Some("after note"));
        assert_eq!(
            state.lock().expect("read Store after retry").as_deref(),
            Some("after note")
        );
    }

    #[tokio::test]
    async fn update_notes_round_trips_through_storage() {
        let storage = create_memory_storage(8).await;
        let record = create_test_record();
        let id = record.id.clone();
        let instance = TrafficStorage::new_record_instance().expect("instance");
        assert!(
            storage
                .reserve_record_instance(&id, instance)
                .await
                .expect("reserve")
        );
        storage
            .save_with_instance(&record, instance)
            .await
            .expect("save should succeed");

        storage
            .update_notes_for_instance(&id, instance, Some("Stored note"))
            .await
            .expect("update notes");

        let restored = storage.get(&id).await.expect("get").expect("record");
        assert_eq!(restored.metadata.notes.as_deref(), Some("Stored note"));
    }

    #[tokio::test]
    async fn same_instance_nonterminal_save_preserves_note_and_explicit_clear() {
        let storage = create_memory_storage(8).await;
        let record = create_test_record();
        let id = record.id.clone();
        let instance = TrafficStorage::new_record_instance().expect("instance");
        assert!(
            storage
                .reserve_record_instance(&id, instance)
                .await
                .expect("reserve")
        );
        storage
            .save_with_instance(&record, instance)
            .await
            .expect("initial save");
        storage
            .update_notes_for_instance(&id, instance, Some("kept"))
            .await
            .expect("save note");

        let mut continuation = record.clone();
        continuation.request.path = "/continuation".to_owned();
        continuation.metadata.notes = None;
        storage
            .save_with_instance(&continuation, instance)
            .await
            .expect("same-token update");
        let saved = storage
            .get(&id)
            .await
            .expect("read continued row")
            .expect("row");
        assert_eq!(saved.metadata.notes.as_deref(), Some("kept"));

        storage
            .update_notes_for_instance(&id, instance, None)
            .await
            .expect("explicit clear");
        continuation.metadata.notes = Some("stale stream value".to_owned());
        storage
            .save_with_instance(&continuation, instance)
            .await
            .expect("post-clear update");
        let cleared = storage
            .get(&id)
            .await
            .expect("read cleared row")
            .expect("row");
        assert_eq!(cleared.metadata.notes, None);

        storage
            .update_notes_for_instance(&id, instance, Some("terminal note"))
            .await
            .expect("terminal note");
        continuation.timing.network = Some(Box::new(crate::timing::NetworkTiming {
            finished_stream: true,
            ..Default::default()
        }));
        storage
            .save_with_instance(&continuation, instance)
            .await
            .expect("terminal update");
        let terminal = storage
            .get(&id)
            .await
            .expect("read terminal row")
            .expect("row");
        assert_eq!(terminal.metadata.notes.as_deref(), Some("terminal note"));
    }

    #[tokio::test]
    async fn pre_guard_nonterminal_replace_reproduces_note_loss() {
        let storage = create_memory_storage(8).await;
        let record = create_test_record();
        let id = record.id.clone();
        let instance = TrafficStorage::new_record_instance().expect("instance");
        assert!(
            storage
                .reserve_record_instance(&id, instance)
                .await
                .expect("reserve")
        );
        storage
            .save_with_instance(&record, instance)
            .await
            .expect("initial save");
        storage
            .update_notes_for_instance(&id, instance, Some("saved note"))
            .await
            .expect("save note");

        let mut later_stream_value = record;
        later_stream_value.metadata.notes = None;
        // This calls the same pre-guard SQL replacement path that the former
        // save_with_instance implementation called without note carry-forward.
        storage
            .save_inner(&later_stream_value)
            .await
            .expect("legacy replacement");
        let observed = storage
            .get(&id)
            .await
            .expect("read replacement")
            .expect("row");
        assert_eq!(observed.metadata.notes, None);
    }

    #[tokio::test]
    async fn stale_same_id_instance_cannot_change_replacement_even_when_content_matches() {
        let storage = create_memory_storage(8).await;
        let record_a = create_test_record();
        let record_b = record_a.clone();
        let id = record_a.id.clone();
        let instance_a = TrafficStorage::new_record_instance().expect("instance A");
        let instance_b = TrafficStorage::new_record_instance().expect("instance B");
        assert!(
            storage
                .reserve_record_instance(&id, instance_a)
                .await
                .expect("reserve A")
        );
        storage
            .save_with_instance(&record_a, instance_a)
            .await
            .expect("save A");
        storage
            .update_notes_for_instance(&id, instance_a, Some("A old note"))
            .await
            .expect("save A note");

        // Preserve A's submitted note intention, then replace the SQL row with
        // an otherwise byte-for-byte identical logical insertion B.
        assert!(
            storage
                .reserve_record_instance(&id, instance_b)
                .await
                .expect("reserve B")
        );
        storage
            .save_with_instance(&record_b, instance_b)
            .await
            .expect("save B before publication");

        assert!(
            storage
                .update_notes_for_instance(&id, instance_a, Some("late A"))
                .await
                .is_err()
        );
        let after_stale = storage.get(&id).await.expect("read B").expect("B exists");
        assert_eq!(after_stale.metadata.notes.as_deref(), None);

        assert!(
            storage
                .update_notes_for_instance(&id, instance_b, Some("B saved note"))
                .await
                .expect("valid B note update")
        );
        let restored = storage
            .get(&id)
            .await
            .expect("read updated B")
            .expect("B exists");
        assert_eq!(restored.metadata.notes.as_deref(), Some("B saved note"));
    }

    #[tokio::test]
    async fn active_instance_missing_row_and_sql_failure_are_errors_and_retryable() {
        let storage = create_memory_storage(8).await;
        let record = create_test_record();
        let id = record.id.clone();
        let instance = TrafficStorage::new_record_instance().expect("instance");
        assert!(
            storage
                .reserve_record_instance(&id, instance)
                .await
                .expect("reserve")
        );
        storage
            .save_with_instance(&record, instance)
            .await
            .expect("save");
        {
            let connection = storage.connection.as_ref().expect("enabled").lock().await;
            connection.execute_batch("CREATE TEMP TRIGGER reject_note BEFORE UPDATE OF notes ON traffic_records BEGIN SELECT RAISE(ABORT, 'controlled failure'); END;").expect("install controlled trigger");
        }
        assert!(
            storage
                .update_notes_for_instance(&id, instance, Some("retry"))
                .await
                .is_err()
        );
        {
            let connection = storage.connection.as_ref().expect("enabled").lock().await;
            connection
                .execute_batch("DROP TRIGGER reject_note;")
                .expect("remove trigger");
        }
        assert!(
            storage
                .update_notes_for_instance(&id, instance, Some("retry"))
                .await
                .expect("retry succeeds")
        );

        {
            let connection = storage.connection.as_ref().expect("enabled").lock().await;
            connection
                .execute("DELETE FROM traffic_records WHERE id=?1", [&id])
                .expect("remove row for zero-row case");
        }
        assert!(
            storage
                .update_notes_for_instance(&id, instance, Some("missing"))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn failed_replacement_save_blocks_notes_until_same_identity_retries() {
        let storage = create_memory_storage(8).await;
        let record_a = create_test_record();
        let id = record_a.id.clone();
        let instance_a = TrafficStorage::new_record_instance().expect("A identity");
        assert!(
            storage
                .reserve_record_instance(&id, instance_a)
                .await
                .expect("reserve A")
        );
        storage
            .save_with_instance(&record_a, instance_a)
            .await
            .expect("save A");

        let mut record_b = record_a.clone();
        record_b.request.path = "/B".to_owned();
        let instance_b = TrafficStorage::new_record_instance().expect("B identity");
        assert!(
            storage
                .reserve_record_instance(&id, instance_b)
                .await
                .expect("reserve B")
        );
        {
            let connection = storage.connection.as_ref().expect("enabled").lock().await;
            connection.execute_batch("CREATE TEMP TRIGGER reject_save BEFORE INSERT ON traffic_records BEGIN SELECT RAISE(ABORT, 'controlled save failure'); END;").expect("install controlled trigger");
        }
        assert!(
            storage
                .save_with_instance(&record_b, instance_b)
                .await
                .is_err()
        );
        assert!(
            storage
                .update_notes_for_instance(&id, instance_a, Some("late A"))
                .await
                .is_err()
        );
        assert!(
            storage
                .update_notes_for_instance(&id, instance_b, Some("early B"))
                .await
                .is_err()
        );
        let still_a = storage
            .get(&id)
            .await
            .expect("read prior row")
            .expect("A remains");
        assert_ne!(still_a.request.path, "/B");
        {
            let connection = storage.connection.as_ref().expect("enabled").lock().await;
            connection
                .execute_batch("DROP TRIGGER reject_save;")
                .expect("remove trigger");
        }
        storage
            .save_with_instance(&record_b, instance_b)
            .await
            .expect("retry B save");
        assert!(
            storage
                .update_notes_for_instance(&id, instance_b, Some("B note"))
                .await
                .expect("B notes after retry")
        );
        let saved_b = storage
            .get(&id)
            .await
            .expect("read saved B")
            .expect("B exists");
        assert_eq!(saved_b.request.path, "/B");
        assert_eq!(saved_b.metadata.notes.as_deref(), Some("B note"));
    }

    #[tokio::test]
    async fn delete_and_bounded_identity_refusal_preserves_existing_instances() {
        let storage = create_memory_storage(1).await;
        let a = create_test_record();
        let a_id = a.id.clone();
        let a_instance = TrafficStorage::new_record_instance().expect("A instance");
        assert!(
            storage
                .reserve_record_instance(&a_id, a_instance)
                .await
                .expect("reserve A")
        );
        storage
            .save_with_instance(&a, a_instance)
            .await
            .expect("save A");
        assert!(storage.delete(&a_id).await.expect("delete A"));
        assert!(
            storage
                .update_notes_for_instance(&a_id, a_instance, Some("stale"))
                .await
                .is_err()
        );

        let b = create_test_record();
        let b_id = b.id.clone();
        let b_instance = TrafficStorage::new_record_instance().expect("B instance");
        assert!(
            storage
                .reserve_record_instance(&b_id, b_instance)
                .await
                .expect("reserve B")
        );
        storage
            .save_with_instance(&b, b_instance)
            .await
            .expect("save B");
        let c = create_test_record();
        let c_instance = TrafficStorage::new_record_instance().expect("C instance");
        assert!(
            !storage
                .reserve_record_instance(&c.id, c_instance)
                .await
                .expect("capacity refusal")
        );
        storage
            .save(&c)
            .await
            .expect("untracked save remains available");
        assert!(
            storage
                .update_notes_for_instance(&b_id, b_instance, Some("stale"))
                .await
                .expect("B's retained identity remains active")
        );

        let disabled = TrafficStorage::new_in_memory()
            .await
            .expect("disabled storage");
        assert!(
            !disabled
                .update_notes_for_instance("missing", b_instance, Some("note"))
                .await
                .expect("disabled remains a no-op")
        );
    }

    #[tokio::test]
    async fn invalidating_dataset_owners_preserves_sql_rows_and_rejects_old_notes() {
        let storage = create_memory_storage(8).await;
        let record = create_test_record();
        let id = record.id.clone();
        let instance = TrafficStorage::new_record_instance().expect("instance");
        assert!(
            storage
                .reserve_record_instance(&id, instance)
                .await
                .expect("reserve")
        );
        storage
            .save_with_instance(&record, instance)
            .await
            .expect("save");
        storage.invalidate_all_instances().await;
        assert!(
            storage
                .update_notes_for_instance(&id, instance, Some("stale clear"))
                .await
                .is_err()
        );
        let retained = storage
            .get(&id)
            .await
            .expect("read retained row")
            .expect("row remains");
        assert_eq!(retained.metadata.notes, None);
    }

    #[tokio::test]
    async fn retention_delete_revokes_only_rows_that_were_deleted() {
        let storage = create_memory_storage(8).await;
        let mut old = create_test_record();
        old.timing.start_time = 100;
        let old_id = old.id.clone();
        let old_instance = TrafficStorage::new_record_instance().expect("old identity");
        assert!(
            storage
                .reserve_record_instance(&old_id, old_instance)
                .await
                .expect("reserve old")
        );
        storage
            .save_with_instance(&old, old_instance)
            .await
            .expect("save old");

        let mut recent = create_test_record();
        recent.timing.start_time = 300;
        let recent_id = recent.id.clone();
        let recent_instance = TrafficStorage::new_record_instance().expect("recent identity");
        assert!(
            storage
                .reserve_record_instance(&recent_id, recent_instance)
                .await
                .expect("reserve recent")
        );
        storage
            .save_with_instance(&recent, recent_instance)
            .await
            .expect("save recent");

        assert_eq!(
            storage.delete_before(200).await.expect("retention delete"),
            1
        );
        assert!(
            storage
                .update_notes_for_instance(&old_id, old_instance, Some("stale"))
                .await
                .is_err()
        );
        assert!(
            storage
                .update_notes_for_instance(&recent_id, recent_instance, Some("still active"))
                .await
                .expect("recent identity remains")
        );
        let retained = storage
            .get(&recent_id)
            .await
            .expect("read recent")
            .expect("row remains");
        assert_eq!(retained.metadata.notes.as_deref(), Some("still active"));
    }

    #[tokio::test]
    async fn same_instance_can_save_following_updates() {
        let storage = create_memory_storage(8).await;
        let record = create_test_record();
        let id = record.id.clone();
        let instance = TrafficStorage::new_record_instance().expect("instance");
        assert!(
            storage
                .reserve_record_instance(&id, instance)
                .await
                .expect("reserve")
        );
        storage
            .save_with_instance(&record, instance)
            .await
            .expect("initial save");
        let mut update = record.clone();
        update.timing.end_time = Some(update.timing.start_time + 1);
        storage
            .save_with_instance(&update, instance)
            .await
            .expect("same session update");
        assert!(
            storage
                .update_notes_for_instance(&id, instance, Some("same session"))
                .await
                .expect("same session notes")
        );

        let restored = storage
            .get(&id)
            .await
            .expect("read row")
            .expect("row exists");
        assert_eq!(restored.metadata.notes.as_deref(), Some("same session"));
    }

    #[tokio::test]
    async fn test_query_by_time() {
        let storage = create_test_storage().await;

        for _ in 0..5 {
            let record = create_test_record();
            storage.save(&record).await.expect("save should succeed");
        }

        let query = TrafficQuery::last_n_minutes(5);
        let result = storage.query(&query).await.expect("query should succeed");

        assert_eq!(result.total_count, 5);
        assert_eq!(result.records.len(), 5);
    }

    #[tokio::test]
    async fn test_delete() {
        let storage = create_test_storage().await;
        let record = create_test_record();
        let id = record.id.clone();

        storage.save(&record).await.expect("save should succeed");

        let deleted = storage.delete(&id).await.expect("delete should succeed");
        assert!(deleted);

        let retrieved = storage.get(&id).await.expect("get should succeed");
        assert!(retrieved.is_none());
    }

    #[tokio::test]
    async fn test_count() {
        let storage = create_test_storage().await;

        for _ in 0..3 {
            let record = create_test_record();
            storage.save(&record).await.expect("save should succeed");
        }

        let count = storage.count().await.expect("count should succeed");
        assert_eq!(count, 3);
    }

    #[tokio::test]
    async fn test_clear() {
        let storage = create_test_storage().await;

        for _ in 0..3 {
            let record = create_test_record();
            storage.save(&record).await.expect("save should succeed");
        }

        storage.clear().await.expect("clear should succeed");

        let count = storage.count().await.expect("count should succeed");
        assert_eq!(count, 0);
    }
}
