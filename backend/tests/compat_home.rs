//! Exercise the real config_dir() migration, including its process-wide OnceLock.
//! Only run where HOME and XDG_CONFIG_HOME can isolate every lookup.
#![cfg(any(target_os = "macos", target_os = "linux"))]

use std::{env, fs, path::Path, process::Command};

use anyhow::{Context, Result, ensure};
use qianlier::{
    model::traffic::TrafficStore,
    settings::{DaoSettings, NetworkMode, config_dir},
};
use rusqlite::Connection;
use serde_json::{Value, json};

const SESSION: &str = include_str!("data/compat/session_store.json");

// Re-exec just this test to avoid mutating the parent environment or sharing
// the cached config path. Check every dirs lookup *before* touching the backend.
fn isolated(run: impl FnOnce(&Path, &Path) -> Result<()>) -> Result<()> {
    const CHILD: &str = "QIANLIER_COMPAT_HOME";
    if let Some(root) = env::var_os(CHILD) {
        let home = Path::new(&root);
        let base = if cfg!(target_os = "macos") {
            home.join("Library/Application Support")
        } else {
            home.join(".config")
        };
        ensure!(home.parent() == Some(env::temp_dir().canonicalize()?.as_path()));
        ensure!(home == env::current_dir()?);
        ensure!(dirs::home_dir().as_deref() == Some(home));
        ensure!(dirs::config_dir().as_ref() == Some(&base));
        if cfg!(target_os = "macos") {
            ensure!(dirs::data_dir().as_ref() == Some(&base));
        }
        run(home, &base.join("qianlier"))?;
        fs::write(home.join("passed"), [])?;
        return Ok(());
    }

    let temp = tempfile::tempdir()?;
    let home = temp.path().canonicalize()?;
    let thread = std::thread::current();
    let name = thread.name().context("expected named test thread")?;
    let output = Command::new(env::current_exe()?)
        .args(["--exact", name, "--nocapture"])
        .current_dir(&home)
        .env(CHILD, &home)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .output()?;
    ensure!(
        output.status.success() && home.join("passed").is_file(),
        "{name} child {}\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[test]
fn partial_settings_keep_overrides_and_migrate_rules_on_save() -> Result<()> {
    isolated(|_, dir| {
        fs::create_dir_all(dir)?;
        let path = dir.join("dao_settings.json");
        fs::write(
            &path,
            r#"{
            "http_port": 9080,
            "https_port": null,
            "network_mode": "pcap",
            "unknown": {"nested": true},
            "rewrite_rules": [{"pattern": "/api/*", "action": "rewrite", "enabled": true}],
            "breakpoint_rules": [{"pattern": "/b", "phase": "request", "enabled": true}],
            "map_rules": [{"pattern": "/m", "type": "local", "target": "file", "enabled": true}]
        }"#,
        )?;
        let settings = DaoSettings::load_from_file();
        assert_eq!(settings.http_port, Some(9080));
        assert_eq!(settings.https_port, None);
        assert_eq!(settings.network_mode, NetworkMode::Capture);
        assert!(settings.body_spill_enabled);
        assert!(!settings.full_persistence);
        assert!(!settings.ssl_proxying_enabled);
        assert_eq!(settings.max_clients, 512);
        let rule = &settings.rewrite_rules[0];
        assert!(!rule.enabled);
        assert!(rule.actions.is_empty());
        assert!(!rule.id.is_empty());
        assert_eq!(rule.name, "Migrated legacy action: rewrite");
        assert_eq!(rule.url_pattern, "/api/*");
        assert_eq!(settings.breakpoint_rules[0].url_pattern, "/b");
        assert_eq!(settings.map_rules[0].url_pattern, "/m");

        settings.save_to_file();
        let saved: Value = serde_json::from_slice(&fs::read(path)?)?;
        assert!(saved.get("unknown").is_none());
        assert_eq!(saved["network_mode"], "capture");
        assert_eq!(saved["rewrite_rules"][0]["url_pattern"], "/api/*");
        assert!(saved["rewrite_rules"][0].get("action").is_none());
        assert_eq!(DaoSettings::load_from_file(), settings);
        Ok(())
    })
}

#[test]
fn missing_or_invalid_settings_default_without_overwriting_input() -> Result<()> {
    isolated(|_, dir| {
        let path = dir.join("dao_settings.json");
        assert_eq!(DaoSettings::load_from_file(), DaoSettings::default());
        assert!(!path.try_exists()?);
        for bad in [
            r#"{"http_port": 9080,"#,
            r#"{"http_port": 9080, "keepalive": 1}"#,
        ] {
            fs::write(&path, bad)?;
            assert_eq!(DaoSettings::load_from_file(), DaoSettings::default());
            assert_eq!(fs::read_to_string(&path)?, bad);
        }
        fs::write(
            path,
            r#"{"full_persistence": true, "body_spill_enabled": false}"#,
        )?;
        let repaired = DaoSettings::load_from_file();
        assert!(repaired.full_persistence);
        assert!(!repaired.body_spill_enabled);
        Ok(())
    })
}

#[cfg(target_os = "macos")]
#[test]
fn xdg_moves_only_missing_files_before_native_zed() -> Result<()> {
    isolated(|home, dir| {
        let old = home.join(".config/qianlier");
        let zed = home.join("Library/Application Support/zed");
        for path in [&old, &zed, dir] {
            fs::create_dir_all(path)?;
        }
        fs::write(dir.join("dao_settings.json"), "current")?;
        fs::write(old.join("dao_settings.json"), "previous")?;
        fs::write(old.join("session_store.json"), SESSION)?;
        fs::write(zed.join("session_store.json"), "oldest")?;
        assert_eq!(config_dir(), dir);
        assert_eq!(
            fs::read_to_string(dir.join("dao_settings.json"))?,
            "current"
        );
        assert_eq!(
            fs::read_to_string(old.join("dao_settings.json"))?,
            "previous"
        );
        assert_eq!(fs::read_to_string(dir.join("session_store.json"))?, SESSION);
        assert!(!old.join("session_store.json").try_exists()?);
        assert_eq!(
            fs::read_to_string(zed.join("session_store.json"))?,
            "oldest"
        );
        Ok(())
    })
}

fn check_zed_move(zed: &Path, dir: &Path) -> Result<()> {
    fs::create_dir_all(zed)?;
    let source = zed.join("session_store.json");
    fs::write(&source, SESSION)?;
    fs::write(zed.join("other.json"), "stay")?;
    assert_eq!(config_dir(), dir);
    assert!(
        !source.try_exists()?,
        "unmigrated source: {}",
        source.display()
    );
    assert_eq!(fs::read_to_string(dir.join("session_store.json"))?, SESSION);
    assert_eq!(fs::read_to_string(zed.join("other.json"))?, "stay");
    Ok(())
}

#[test]
fn migrates_documented_dot_config_zed_store() -> Result<()> {
    isolated(|home, dir| check_zed_move(&home.join(".config/zed"), dir))
}

#[cfg(target_os = "macos")]
#[test]
fn migrates_native_zed_store() -> Result<()> {
    isolated(|home, dir| check_zed_move(&home.join("Library/Application Support/zed"), dir))
}

#[cfg(target_os = "macos")]
#[test]
fn native_zed_precedes_dot_config_zed_and_keeps_current_settings() -> Result<()> {
    isolated(|home, dir| {
        let native = home.join("Library/Application Support/zed");
        let old = home.join(".config/zed");
        let previous = home.join(".config/qianlier");
        for path in [dir, &native, &old, &previous] {
            fs::create_dir_all(path)?;
        }
        let current = r#"{"http_port": 9001}"#;
        let stale = r#"{"http_port": 9002}"#;
        fs::write(dir.join("dao_settings.json"), current)?;
        fs::write(previous.join("dao_settings.json"), stale)?;
        fs::write(native.join("session_store.json"), SESSION)?;
        fs::write(old.join("session_store.json"), "older")?;

        assert_eq!(DaoSettings::load_from_file().http_port, Some(9001));
        assert_eq!(fs::read_to_string(dir.join("dao_settings.json"))?, current);
        assert_eq!(
            fs::read_to_string(previous.join("dao_settings.json"))?,
            stale
        );
        assert_eq!(fs::read_to_string(dir.join("session_store.json"))?, SESSION);
        assert!(!native.join("session_store.json").try_exists()?);
        assert_eq!(fs::read_to_string(old.join("session_store.json"))?, "older");
        Ok(())
    })
}

#[test]
fn zed_cannot_overwrite_current_session() -> Result<()> {
    isolated(|home, dir| {
        fs::create_dir_all(dir)?;
        fs::write(dir.join("session_store.json"), "current")?;
        let old = home.join(".config/zed");
        fs::create_dir_all(&old)?;
        fs::write(old.join("session_store.json"), SESSION)?;
        assert_eq!(config_dir(), dir);
        assert_eq!(
            fs::read_to_string(dir.join("session_store.json"))?,
            "current"
        );
        assert_eq!(fs::read_to_string(old.join("session_store.json"))?, SESSION);
        Ok(())
    })
}

#[test]
fn full_session_restores_only_details_and_round_trips_all_legacy_fields() -> Result<()> {
    isolated(|_, dir| {
        fs::create_dir_all(dir)?;
        let path = dir.join("session_store.json");
        fs::write(&path, SESSION)?;
        assert!(TrafficStore::new(false, false).is_empty());
        assert_eq!(fs::read_to_string(&path)?, SESSION);
        let mut store = TrafficStore::new(true, false);
        assert_eq!(store.len(), 1);
        assert!(store.get_by_id("summary-only").is_none());
        let record = store.get_by_id("legacy").context("missing full detail")?;
        // 4d46f4c predates aggregated frames and the streaming body flag.
        let mut expected = serde_json::from_str::<Value>(SESSION)?[1].take();
        expected["detail"]["ws_frames"] = json!([]);
        expected["detail"]["response"]["body_omitted"] = json!(false);
        assert_eq!(serde_json::to_value(record.as_proxy())?, expected["detail"]);
        store.persist();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&path)?)?,
            json!([expected])
        );
        store.set_full_persistence(false);
        store.clear()?;
        let mut reopened = TrafficStore::new(true, false);
        assert_eq!(reopened.len(), 1);
        reopened.clear()?;
        assert!(TrafficStore::new(true, false).is_empty());
        Ok(())
    })
}

#[test]
fn pre_tunnel_session_defaults_to_proxy_without_losing_other_records() -> Result<()> {
    isolated(|_, dir| {
        fs::create_dir_all(dir)?;
        let mut rows: Vec<Value> = serde_json::from_str(SESSION)?;
        // ae17aa0 serialized only proxy records, before MetadataRecord.source.
        let mut old = rows[1].clone();
        old["id"] = json!("pre-tunnel");
        old["detail"]["id"] = json!("pre-tunnel");
        let metadata = old["detail"]["metadata"]
            .as_object_mut()
            .context("metadata")?;
        for key in [
            "source",
            "device_id",
            "device_name",
            "connection_id",
            "tunnel_type",
        ] {
            metadata.remove(key).context("unexpected fixture schema")?;
        }
        rows.push(old);
        fs::write(dir.join("session_store.json"), serde_json::to_vec(&rows)?)?;
        let store = TrafficStore::new(true, false);
        assert_eq!(
            store.len(),
            2,
            "both complete records must survive; pre-tunnel detail parse error: {:?}",
            serde_json::from_value::<proxy::TrafficRecord>(rows[2]["detail"].clone()).err()
        );
        assert!(store.get_by_id("legacy").is_some());
        let record = store
            .get_by_id("pre-tunnel")
            .context("missing pre-tunnel record")?;
        let detail = record.as_proxy().context("expected proxy detail")?;
        assert_eq!(detail.metadata.source, proxy::TrafficSource::Proxy);
        assert_eq!(detail.metadata.notes.as_deref(), Some("保留备注"));

        store.persist();
        let reopened = TrafficStore::new(true, false);
        assert_eq!(reopened.len(), 2);
        for row in &mut rows[1..] {
            let id = row["id"].as_str().context("fixture ID")?;
            let record = reopened.get_by_id(id).context("missing reopened record")?;
            let mut expected = row["detail"].take();
            expected["ws_frames"] = json!([]);
            expected["response"]["body_omitted"] = json!(false);
            if expected["metadata"].get("source").is_none() {
                expected["metadata"]["source"] = json!("proxy");
                for key in ["device_id", "device_name", "connection_id", "tunnel_type"] {
                    expected["metadata"][key] = Value::Null;
                }
            }
            assert_eq!(serde_json::to_value(record.as_proxy())?, expected);
        }
        Ok(())
    })
}

#[test]
fn legacy_source_default_does_not_accept_invalid_metadata() -> Result<()> {
    let mut detail = serde_json::from_str::<Value>(SESSION)?[1]["detail"].take();
    for invalid in [Value::Null, json!("unknown"), json!(1)] {
        detail["metadata"]["source"] = invalid;
        assert!(serde_json::from_value::<proxy::TrafficRecord>(detail.clone()).is_err());
    }
    let metadata = detail["metadata"].as_object_mut().context("metadata")?;
    metadata.remove("source").context("source")?;
    metadata.remove("client_addr").context("client_addr")?;
    assert!(serde_json::from_value::<proxy::TrafficRecord>(detail).is_err());
    Ok(())
}

#[test]
fn startup_prunes_spill_to_fifty_thousand_without_restoring_sessions() -> Result<()> {
    isolated(|_, dir| {
        fs::create_dir_all(dir)?;
        let db = Connection::open(dir.join("body_spill.db"))?;
        db.execute_batch(
            "CREATE TABLE spilled_records (
            id TEXT PRIMARY KEY, started_at INTEGER NOT NULL, payload TEXT NOT NULL
        );",
        )?;
        // Count pruning only needs unique keys and ordered timestamps.
        db.execute(
            "WITH RECURSIVE seq(n) AS (
            VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n < 50001
        ) INSERT INTO spilled_records SELECT 'row-' || n, ?1 - n, '{}' FROM seq",
            [time::Timestamp::now().as_milliseconds()],
        )?;
        let store = TrafficStore::new(false, true);
        assert!(store.is_empty());
        let counts: (i64, i64, i64) = db.query_row(
            "SELECT count(*), sum(id='row-50000'), sum(id='row-50001') FROM spilled_records",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert_eq!(counts, (50_000, 1, 0));
        Ok(())
    })
}
