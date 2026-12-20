//! Fixed legacy input, independent of the current serializers and schema builders.

use anyhow::{Context, Result};
use proxy::{BodyContent, StorageConfig, TrafficSource, TrafficStorage, TunnelType};
use qianlier::model::spill::{BodySpillStore, DEFAULT_RETENTION_DAYS};
use rusqlite::{Connection, params};
use serde_json::Value;
use std::fs;
use time::{SignedDuration, Timestamp, UtcDateTime, format_description::well_known::Rfc3339};
use tunnel_core::types::DeviceId;
use tunnel_gateway::SessionManager;

#[test]
fn paired_devices_with_and_without_keys_survive_registry_rewrite() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    fs::write(
        dir.join("devices.json"),
        r#"[
        {"device_id":"phone","device_name":"测试机",
         "public_key_hex":"000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
         "paired_at":"2024-05-01T12:00:00+08:00","last_seen":"2024-05-02T04:30:00.123Z"},
        {"device_id":"tablet","device_name":"Tablet",
         "paired_at":"2024-04-01T00:00:00Z","last_seen":"2024-04-02T00:00:00Z"}
    ]"#,
    )?;

    let phone = DeviceId("phone".into());
    let tablet = DeviceId("tablet".into());
    let check_phone = |manager: &SessionManager| -> Result<()> {
        let info = manager
            .device_info(&phone)
            .context("missing paired phone")?;
        assert_eq!(info.device_name, "测试机");
        assert_eq!(
            info.paired_at,
            UtcDateTime::parse("2024-05-01T04:00:00Z", &Rfc3339)?
        );
        assert_eq!(
            info.last_seen,
            UtcDateTime::parse("2024-05-02T04:30:00.123Z", &Rfc3339)?
        );
        assert_eq!(manager.device_public_key(&phone), Some((0..32).collect()));
        assert!(manager.active_sessions().is_empty());
        Ok(())
    };

    let manager = SessionManager::with_data_dir(dir.to_owned());
    assert_eq!(manager.authorized_devices().len(), 2);
    check_phone(&manager)?;
    assert!(manager.is_device_authorized(&tablet));
    assert_eq!(manager.device_public_key(&tablet), None);
    manager.revoke_device(&tablet)?;
    let reopened = SessionManager::with_data_dir(dir.to_owned());
    assert!(!reopened.is_device_authorized(&tablet));
    check_phone(&reopened)
}

#[test]
fn spill_reopens_legacy_schema_and_prunes_at_seven_days() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("body_spill.db");
    let db = Connection::open(&path)?;
    db.execute_batch(
        "CREATE TABLE spilled_records (
        id TEXT PRIMARY KEY, started_at INTEGER NOT NULL, payload TEXT NOT NULL
    );
    CREATE INDEX idx_spilled_started ON spilled_records (started_at);",
    )?;
    let now = Timestamp::now();
    let session: Value = serde_json::from_str(include_str!("data/compat/session_store.json"))?;
    let mut payload = session[1]["detail"].clone();
    // Straddle the documented cutoff with enough margin for slow CI.
    for (id, age_hours) in [("expired", 169), ("recent", 167)] {
        let started = (now - SignedDuration::hours(age_hours)).as_milliseconds();
        payload["id"] = id.into();
        payload["timing"]["start_time"] = started.into();
        db.execute(
            "INSERT INTO spilled_records (id, started_at, payload) VALUES (?1, ?2, ?3)",
            params![id, started, payload.to_string()],
        )?;
    }
    drop(db);

    assert_eq!(DEFAULT_RETENTION_DAYS, 7);
    let cache = BodySpillStore::open(temp.path(), 50_000, DEFAULT_RETENTION_DAYS)?;
    assert!(cache.get("expired")?.is_none());
    let row = cache.get("recent")?.context("retained row")?;
    let record = row.as_proxy().context("proxy payload")?;
    payload["ws_frames"] = serde_json::json!([]);
    payload["response"]["body_omitted"] = false.into();
    assert_eq!(serde_json::to_value(record)?, payload);

    let mut updated = record.clone();
    updated.metadata.notes = Some("updated".into());
    cache.put(&updated)?;
    drop(cache);
    let db = Connection::open(path)?;
    assert_eq!(
        db.query_row("SELECT count(*) FROM spilled_records", [], |row| row
            .get::<_, i64>(0))?,
        1
    );
    let saved: String = db.query_row(
        "SELECT payload FROM spilled_records WHERE id='recent'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(
        serde_json::from_str::<Value>(&saved)?,
        serde_json::to_value(updated)?
    );
    Ok(())
}

const PRE_TUNNEL_SQL: &str = include_str!("data/compat/proxy_traffic.sql");

#[tokio::test]
async fn pre_tunnel_sqlite_opens_and_reads_proxy_row() -> Result<()> {
    let temp = tempfile::tempdir()?;
    Connection::open(temp.path().join("proxy_traffic.db"))?.execute_batch(PRE_TUNNEL_SQL)?;
    let store = TrafficStorage::new(StorageConfig {
        enabled: true,
        storage_path: temp.path().to_owned(),
        ..Default::default()
    })
    .await?;
    let record = store.get("old").await?.context("missing pre-tunnel row")?;
    assert_eq!(record.metadata.source, TrafficSource::Proxy);
    assert_eq!(record.metadata.device_id, None);
    assert_eq!(record.metadata.notes.as_deref(), Some("keep me"));
    assert_eq!(record.metadata.replay_of.as_deref(), Some("original"));
    assert_eq!(record.request.headers["accept"], ["*/*"]);
    let response = record.response.as_ref().context("response")?;
    let body = response.body.as_ref().context("response body")?;
    assert!(matches!(&body.content, BodyContent::Text(text) if text == "ok"));

    let mut new = record.clone();
    new.id = "new".into();
    new.metadata.source = TrafficSource::Tunnel;
    new.metadata.device_id = Some("phone".into());
    store.save(&new).await?;
    drop(store);

    let reopened = TrafficStorage::new(StorageConfig {
        enabled: true,
        storage_path: temp.path().to_owned(),
        ..Default::default()
    })
    .await?;
    assert_eq!(reopened.count().await?, 2);
    let old = reopened.get("old").await?.context("lost old row")?;
    assert_eq!(serde_json::to_value(old)?, serde_json::to_value(record)?);
    let added = reopened.get("new").await?.context("lost new row")?;
    assert_eq!(added.metadata.source, TrafficSource::Tunnel);
    assert_eq!(added.metadata.device_id.as_deref(), Some("phone"));

    let db = Connection::open(temp.path().join("proxy_traffic.db"))?;
    let indexes: i64 = db.query_row(
        "SELECT count(*) FROM pragma_index_list('traffic_records')
         WHERE name IN ('idx_traffic_device_id', 'idx_traffic_connection_id')",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(indexes, 2);
    Ok(())
}

#[tokio::test]
async fn tunnel_sqlite_adds_device_name_and_inspection_mode_idempotently() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let db = Connection::open(temp.path().join("proxy_traffic.db"))?;
    db.execute_batch(PRE_TUNNEL_SQL)?;
    // 4d46f4c added these four columns before device_name / inspection_mode.
    db.execute_batch(
        r#"
        ALTER TABLE traffic_records ADD COLUMN device_id TEXT;
        ALTER TABLE traffic_records ADD COLUMN connection_id TEXT;
        ALTER TABLE traffic_records ADD COLUMN tunnel_type TEXT;
        ALTER TABLE traffic_records ADD COLUMN traffic_source TEXT NOT NULL DEFAULT 'proxy';
        UPDATE traffic_records SET device_id='phone', connection_id='conn-1',
            tunnel_type='"lan_direct"', traffic_source='"tunnel"';
    "#,
    )?;
    drop(db);

    for _ in 0..2 {
        let store = TrafficStorage::new(StorageConfig {
            enabled: true,
            storage_path: temp.path().to_owned(),
            ..Default::default()
        })
        .await?;
        let record = store.get("old").await?.context("missing tunnel row")?;
        assert_eq!(record.metadata.source, TrafficSource::Tunnel);
        assert_eq!(record.metadata.tunnel_type, Some(TunnelType::LanDirect));
        assert_eq!(record.metadata.device_id.as_deref(), Some("phone"));
        assert_eq!(record.metadata.connection_id.as_deref(), Some("conn-1"));
        assert_eq!(record.metadata.device_name, None);
        assert_eq!(record.metadata.inspection_mode, None);
        assert_eq!(record.metadata.notes.as_deref(), Some("keep me"));
        assert_eq!(record.metadata.replay_of.as_deref(), Some("original"));
        assert_eq!(record.request.headers["accept"], ["*/*"]);
        let response = record.response.context("response")?;
        assert_eq!(response.status_code, 200);
        let body = response.body.context("response body")?;
        assert!(matches!(body.content, BodyContent::Text(text) if text == "ok"));
    }
    Ok(())
}
