use crate::config::StorageConfig;
use crate::error::{ProxyError, ProxyResult};
use crate::record::{QueryOrderBy, QueryResult, TrafficQuery, TrafficRecord, TrafficSummary};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Mutex;

pub struct TrafficStorage {
    config: StorageConfig,
    // `None` when storage is disabled: every write/read short-circuits and the
    // hot path does no JSON serialization or SQLite work (see memory-budget.md).
    connection: Option<Arc<Mutex<rusqlite::Connection>>>,
}

impl TrafficStorage {
    pub async fn update_notes(&self, id: &str, notes: Option<&str>) -> ProxyResult<()> {
        let Some(connection) = self.connection.as_ref() else {
            return Ok(());
        };
        let connection = connection.lock().await;
        connection
            .execute(
                "UPDATE traffic_records SET notes = ?1 WHERE id = ?2",
                rusqlite::params![notes, id],
            )
            .map_err(|error| ProxyError::StorageError(error.to_string()))?;
        Ok(())
    }
    pub async fn new(config: StorageConfig) -> ProxyResult<Self> {
        if !config.enabled {
            return Ok(Self {
                config,
                connection: None,
            });
        }
        let db_path = config.storage_path.join(crate::constants::STORAGE_DB_NAME);
        let mut connection = Self::open_connection(&db_path)?;
        Self::initialize_schema(&mut connection)
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;

        Ok(Self {
            config,
            connection: Some(Arc::new(Mutex::new(connection))),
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
        let Some(conn) = self.connection.as_ref() else {
            return Ok(false);
        };
        let conn = conn.lock().await;

        let affected = conn
            .execute("DELETE FROM traffic_records WHERE id = ?1", [id])
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;

        Ok(affected > 0)
    }

    pub async fn delete_before(&self, timestamp: u64) -> ProxyResult<usize> {
        let Some(conn) = self.connection.as_ref() else {
            return Ok(0);
        };
        let conn = conn.lock().await;

        let affected = conn
            .execute(
                "DELETE FROM traffic_records WHERE start_time < ?1",
                [timestamp as i64],
            )
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;

        Ok(affected)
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
        let Some(conn) = self.connection.as_ref() else {
            return Ok(());
        };
        let conn = conn.lock().await;

        conn.execute("DELETE FROM traffic_records", [])
            .map_err(|e| ProxyError::StorageError(e.to_string()))?;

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
    async fn update_notes_round_trips_through_storage() {
        let storage = create_test_storage().await;
        let record = create_test_record();
        let id = record.id.clone();
        storage.save(&record).await.expect("save should succeed");

        storage
            .update_notes(&id, Some("Stored note"))
            .await
            .expect("update notes");

        let restored = storage.get(&id).await.expect("get").expect("record");
        assert_eq!(restored.metadata.notes.as_deref(), Some("Stored note"));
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
