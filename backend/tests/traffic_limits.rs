//! Exercise the public store against a fixed old session format and a real SQLite cache.
use anyhow::{Context, Result};
use qianlier::model::traffic::{RawTraffic, TrafficRecord, TrafficStore, record_id};
use rusqlite::Connection;
use serde_json::Value;
use std::fs;

const LIMIT: usize = 256 * 1024 * 1024;
const SESSION: &str = "session_store.json";

fn legacy() -> Value {
    let mut rows: Vec<Value> =
        serde_json::from_str(include_str!("data/compat/session_store.json")).unwrap();
    rows.remove(1)
}

// Non-truncated bodies charge at least their declared size. Exercise the real
// estimator and JSON reader without materializing hundreds of MiB per test.
fn row(id: &str, size: usize) -> Value {
    let mut row = legacy();
    row["id"] = id.into();
    row["detail"]["id"] = id.into();
    row["detail"]["timing"]["start_time"] = time::Timestamp::now().as_milliseconds().into();
    row["detail"]["response"]["body"]["size"] = size.into();
    row
}

fn proxy(id: &str, size: usize) -> TrafficRecord {
    TrafficRecord::Proxy(serde_json::from_value(row(id, size)["detail"].take()).unwrap())
}

fn response_size(store: &TrafficStore, id: &str) -> Result<usize> {
    let detail = store.get_by_id(id).context("missing detail")?;
    let proxy = detail.as_proxy().context("expected proxy")?;
    let response = proxy.response.as_ref().context("missing response")?;
    Ok(response.body.as_ref().context("missing body")?.size)
}

fn db_ids(dir: &tempfile::TempDir) -> Result<Vec<String>> {
    let db = Connection::open(dir.path().join("body_spill.db"))?;
    let mut query = db.prepare("SELECT id FROM spilled_records ORDER BY id")?;
    Ok(query
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

fn check_window(store: &TrafficStore) {
    let bytes = store.retained_bytes();
    eprintln!(
        "hot={} bytes={bytes} cold={}",
        store.hot_len(),
        store.cold_summaries().len()
    );
    assert!(store.hot_len() <= 5000);
    assert!(bytes <= LIMIT || store.hot_len() == 1);
    assert_eq!(
        bytes,
        store
            .hot_records()
            .iter()
            .map(|r| r.as_proxy().unwrap().retained_memory_bytes())
            .sum::<usize>()
    );
}

#[test]
fn restore_count_spills_oldest_without_rewriting_legacy_session() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(SESSION);
    let mut item = legacy();
    item["detail"]["timing"]["start_time"] = time::Timestamp::now().as_milliseconds().into();
    let mut rows = Vec::with_capacity(5001);
    for n in (0..=5000).rev() {
        item["id"] = n.to_string().into();
        item["detail"]["id"] = n.to_string().into();
        rows.push(item.to_string());
    }
    let json = format!("[{}]", rows.join(","));
    fs::write(&path, &json)?;
    let store = TrafficStore::new_in(dir.path(), true, true);
    check_window(&store);
    assert_eq!(store.hot_len(), 5000);
    assert_eq!(record_id(&store.hot_records()[0]), Some("5000"));
    assert_eq!(record_id(&store.hot_records()[4999]), Some("1"));
    assert_eq!(store.cold_summaries().len(), 1);
    assert_eq!(store.cold_summaries()[0].id, "0");
    assert_eq!(db_ids(&dir)?, ["0"]);
    assert!(store.get_by_id("0").is_some());
    assert_eq!(fs::read_to_string(path)?, json);
    Ok(())
}

#[test]
fn restore_bytes_keeps_only_newest_oversize_and_preserves_cold_edits_on_reopen() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let json = serde_json::to_vec(&[row("new", LIMIT + 1), row("mid", 6), row("old", 6)])?;
    let path = dir.path().join(SESSION);
    fs::write(&path, &json)?;
    for spill in [false, true] {
        let mut store = TrafficStore::new_in(dir.path(), true, spill);
        check_window(&store);
        assert_eq!(store.hot_len(), 1);
        assert_eq!(record_id(&store.hot_records()[0]), Some("new"));
        assert!(store.retained_bytes() > LIMIT);
        assert_eq!(store.get_by_id("old").is_some(), spill);
        if spill {
            assert_eq!(
                store
                    .cold_summaries()
                    .iter()
                    .map(|r| r.id.as_str())
                    .collect::<Vec<_>>(),
                ["mid", "old"]
            );
            store.update_notes("old", "edited".into())?;
        }
    }
    let restored = TrafficStore::new_in(dir.path(), true, true);
    check_window(&restored);
    let detail = restored.get_by_id("old").context("missing spilled row")?;
    assert_eq!(
        detail.as_proxy().unwrap().metadata.notes.as_deref(),
        Some("edited")
    );
    assert_eq!(db_ids(&dir)?, ["mid", "old"]);
    assert_eq!(fs::read(path)?, json);
    Ok(())
}

#[test]
fn growth_rechecks_bytes_without_reordering_or_persisting_evicted_rows() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), true, true);
    store.add_traffic_record(proxy("old", 6));
    store.add_traffic_record(proxy("new", LIMIT / 2));
    store.add_traffic_record(proxy("old", LIMIT / 2));
    check_window(&store);
    assert_eq!(store.hot_len(), 1);
    assert_eq!(record_id(&store.hot_records()[0]), Some("new"));
    assert_eq!(db_ids(&dir)?, ["old"]);
    assert_eq!(response_size(&store, "old")?, LIMIT / 2);
    let json: Vec<Value> = serde_json::from_slice(&fs::read(dir.path().join(SESSION))?)?;
    assert_eq!(json.len(), 1);
    assert_eq!(json[0]["id"], "new");
    store.add_traffic_record(proxy("new", 6));
    check_window(&store);
    Ok(())
}

#[test]
fn repeated_proxy_after_eviction_has_one_row_and_one_current_payload() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), false, true);
    store.add_traffic_record(proxy("again", 6));
    store.add_traffic_record(proxy("big", LIMIT));
    assert_eq!(db_ids(&dir)?, ["again"]);
    store.add_traffic_record(proxy("again", 42));
    check_window(&store);
    assert_eq!(store.len(), 2);
    assert_eq!(db_ids(&dir)?, ["big"]);
    store.add_traffic_record(proxy("last", LIMIT));
    assert_eq!(db_ids(&dir)?, ["again", "big"]);
    assert_eq!(store.len(), 3);
    assert_eq!(store.cold_summaries()[0].id, "again");
    assert_eq!(response_size(&store, "again")?, 42);
    store.set_body_spill(false);
    assert!(store.cold_summaries().is_empty());
    assert!(db_ids(&dir)?.is_empty());
    assert!(store.get_by_id("again").is_none());
    assert_eq!(store.hot_len(), 1);
    Ok(())
}

fn packet(timestamp: i64, byte: u8, capacity: usize) -> RawTraffic {
    let mut raw_bytes = Vec::with_capacity(capacity);
    raw_bytes.push(byte);
    RawTraffic {
        timestamp,
        source: "local".into(),
        destination: "test".into(),
        protocol: "UDP".into(),
        size: 1,
        metadata: Default::default(),
        raw_bytes,
        captured_length: 1,
        truncated: false,
        layers: vec![],
    }
}

#[test]
fn mixed_growth_evicts_in_arrival_order_and_clear_releases_records() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), true, true);
    store.add_traffic_record(proxy("first", 6));
    store.add_traffic_record(TrafficRecord::Capture(packet(42, 11, LIMIT / 4)));
    let first = record_id(&store.hot_records()[0]).unwrap().to_owned();
    let evicted = std::sync::Arc::downgrade(&store.hot_records()[0]);
    store.add_traffic_record(TrafficRecord::Vpn(packet(60, 22, LIMIT / 4)));
    let before = store.retained_bytes();
    let mut survivors = Vec::new();
    for (ts, byte) in [(42, 33), (10, 44)] {
        store.add_traffic_record(TrafficRecord::Capture(packet(ts, byte, 1)));
        survivors.push((record_id(&store.hot_records()[0]).unwrap().to_owned(), byte));
    }
    let packet_bytes = store.retained_bytes() - before;
    store.add_traffic_record(proxy("latest", 6));
    assert_eq!(store.hot_len(), 6);
    store.add_traffic_record(proxy("latest", LIMIT - 8192));
    let proxy_bytes = store.hot_records()[0]
        .as_proxy()
        .unwrap()
        .retained_memory_bytes();
    assert_eq!(store.hot_len(), 3);
    assert_eq!(store.retained_bytes(), proxy_bytes + packet_bytes);
    assert!(store.retained_bytes() <= LIMIT);
    assert!(evicted.upgrade().is_none());
    assert!(store.get_by_id(&first).is_none());
    for (record, (id, byte)) in store.hot_records()[1..].iter().zip(survivors.iter().rev()) {
        assert_eq!(record_id(record), Some(id.as_str()));
        let Some(TrafficRecord::Capture(raw)) = store.get_by_id(id) else {
            anyhow::bail!("missing capture {id}");
        };
        assert_eq!(raw.raw_bytes, [*byte]);
    }
    assert_eq!(store.cold_summaries().len(), 1);
    assert_eq!(db_ids(&dir)?, ["first"]);
    assert!(store.get_by_id("first").is_some());
    let session = dir.path().join(SESSION);
    let saved: Vec<Value> = serde_json::from_slice(&fs::read(&session)?)?;
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["id"], "latest");
    eprintln!(
        "mixed hot={} bytes={} cold=1 evicted={first} survivors={survivors:?}",
        store.hot_len(),
        store.retained_bytes()
    );
    let handles: Vec<_> = store
        .hot_records()
        .iter()
        .map(std::sync::Arc::downgrade)
        .collect();
    store.clear()?;
    assert!(handles.iter().all(|weak| weak.upgrade().is_none()));
    assert!(store.is_empty());
    assert_eq!(store.retained_bytes(), 0);
    assert!(db_ids(&dir)?.is_empty());
    assert_eq!(fs::read_to_string(session)?, "[]");
    assert!(store.get_by_id("first").is_none());
    assert!(
        survivors
            .iter()
            .all(|(id, _)| store.get_by_id(id).is_none())
    );
    Ok(())
}

#[test]
fn stored_truncated_request_and_response_keep_original_sizes_and_prefixes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), false, true);
    let cap = proxy::ProxyConfig::default().max_body_capture_size;
    assert_eq!(cap, 2 * 1024 * 1024);
    // Inject already captured prefixes at the storage boundary.
    let TrafficRecord::Proxy(mut record) = proxy("cut", 6) else {
        unreachable!()
    };
    record.request.body = None;
    record.response.as_mut().unwrap().body = None;
    let overhead = record.retained_memory_bytes();
    let prefix = |c: &str, size| proxy::BodyRecord {
        size,
        ..proxy::BodyRecord::new_text(c.repeat(cap), true)
    };
    record.request.body = Some(prefix("q", cap + 1));
    record.request.content_length = Some((cap + 1) as u64);
    let response = record.response.as_mut().unwrap();
    response.body = Some(prefix("s", cap + 2));
    response.content_length = Some((cap + 2) as u64);
    store.add_traffic_record(TrafficRecord::Proxy(record));
    assert_eq!(store.retained_bytes(), overhead + 2 * cap);
    store.add_traffic_record(proxy("large", LIMIT));
    assert_eq!(db_ids(&dir)?, ["cut"]);
    assert_eq!(
        store.cold_summaries()[0].response_size,
        Some((cap + 2) as u64)
    );
    let detail = store.get_by_id("cut").context("missing cold body")?;
    let record = detail.as_proxy().unwrap();
    for (body, size, byte) in [
        (&record.request.body, cap + 1, b'q'),
        (&record.response.as_ref().unwrap().body, cap + 2, b's'),
    ] {
        let body = body.as_ref().unwrap();
        assert!(body.truncated);
        assert_eq!(body.size, size);
        let proxy::BodyContent::Text(text) = &body.content else {
            anyhow::bail!("expected text")
        };
        assert_eq!(text.len(), cap);
        assert!(text.bytes().all(|b| b == byte));
    }
    Ok(())
}

#[test]
fn duplicate_session_ids_keep_newest_detail_and_leave_unrelated_spill_intact() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), false, true);
    store.add_traffic_record(proxy("unrelated", 6));
    store.add_traffic_record(proxy("large", LIMIT));
    drop(store);
    let path = dir.path().join(SESSION);
    let json = serde_json::to_vec(&[row("same", 42), row("same", LIMIT)])?;
    fs::write(&path, &json)?;
    let store = TrafficStore::new_in(dir.path(), true, true);
    assert_eq!(store.len(), 1);
    assert_eq!(
        store.retained_bytes(),
        proxy("same", 42)
            .as_proxy()
            .unwrap()
            .retained_memory_bytes()
    );
    assert!(store.cold_summaries().is_empty());
    assert_eq!(db_ids(&dir)?, ["unrelated"]);
    assert_eq!(fs::read(path)?, json);
    Ok(())
}

#[test]
fn replacement_at_byte_limit_keeps_both_until_one_more_byte() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), false, false);
    store.add_traffic_record(proxy("one", 6));
    store.add_traffic_record(proxy("two", 6));
    let exact = LIMIT - store.retained_bytes() + 6;
    store.add_traffic_record(proxy("two", exact));
    assert_eq!(store.retained_bytes(), LIMIT);
    assert_eq!(store.hot_len(), 2);
    store.add_traffic_record(proxy("two", exact + 1));
    check_window(&store);
    assert_eq!(store.len(), 1);
    assert!(store.get_by_id("one").is_none());
    assert_eq!(response_size(&store, "two")?, exact + 1);
    Ok(())
}

#[test]
fn failed_restore_spill_leaves_session_intact_without_phantom_summary() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(SESSION);
    let json = serde_json::to_vec(&[row("new", LIMIT), row("old", 6)])?;
    fs::write(&path, &json)?;
    drop(TrafficStore::new_in(dir.path(), false, true));
    let db = Connection::open(dir.path().join("body_spill.db"))?;
    db.execute_batch(
        "CREATE TRIGGER reject_insert BEFORE INSERT ON spilled_records
                        BEGIN SELECT RAISE(FAIL, 'synthetic write failure'); END;",
    )?;
    let store = TrafficStore::new_in(dir.path(), true, true);
    assert_eq!(store.hot_len(), 1);
    assert!(store.cold_summaries().is_empty());
    assert!(db_ids(&dir)?.is_empty());
    assert!(store.get_by_id("old").is_none());
    assert_eq!(fs::read(path)?, json);
    Ok(())
}

#[test]
fn network_summary_and_selected_decoding_survive_spill_and_clear() -> Result<()> {
    use flate2::{Compression, write::GzEncoder};
    use proxy::timing::{NetworkTiming, Span};
    use qianlier::model::measurement::decoded_size;
    use std::io::Write;
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), false, true);
    let TrafficRecord::Proxy(mut r) = proxy("stream", 1) else {
        unreachable!()
    };
    assert!(r.timing.network.is_none());
    let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
    gzip.write_all(&[b'a'; 65536])?;
    let bytes = gzip.finish()?;
    r.request.method = "GET".into();
    let res = r.response.as_mut().unwrap();
    res.status_code = 200;
    res.headers
        .insert("Content-Encoding".into(), vec!["gzip".into()]);
    res.body = Some(proxy::BodyRecord::new_base64(&bytes, false));
    assert_eq!(decoded_size(&r), Some(65536));
    r.response
        .as_mut()
        .unwrap()
        .body
        .as_mut()
        .unwrap()
        .truncated = true;
    assert_eq!(decoded_size(&r), None);
    r.timing.network = Some(Box::new(NetworkTiming {
        total: 1000,
        dns: Some(Span {
            start: 20,
            end: 110,
        }),
        download_bytes: Some(bytes.len() as u64),
        encoded: true,
        ..Default::default()
    }));
    store.add_traffic_record(TrafficRecord::Proxy(r.clone()));
    store.add_traffic_record(proxy("evict", LIMIT + 1));
    let m = store.cold_summaries()[0].measurement;
    assert_eq!(m.phases[2], Some(90));
    assert_eq!(m.download, Some(bytes.len() as u64));
    assert!(m.truncated && m.encoded);
    assert_eq!(
        store
            .get_by_id("stream")
            .unwrap()
            .as_proxy()
            .unwrap()
            .timing
            .network
            .as_ref()
            .unwrap()
            .total,
        1000
    );
    r.timing.network.as_mut().unwrap().finished_stream = true;
    store.clear()?;
    store.add_traffic_record(TrafficRecord::Proxy(r));
    assert!(store.get_by_id("stream").is_none());
    assert!(store.cold_summaries().is_empty());
    Ok(())
}

#[test]
fn conditional_304_keeps_its_own_zero_transfer_through_eviction() -> Result<()> {
    use proxy::timing::NetworkTiming;
    use qianlier::model::measurement::{Measurement, decoded_size};
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), false, true);
    let TrafficRecord::Proxy(mut r) = proxy("conditional", 1) else {
        unreachable!()
    };
    r.request.method = "GET".into();
    let res = r.response.as_mut().unwrap();
    res.status_code = 304;
    res.content_length = Some(65536);
    res.body = None;
    assert_eq!(Measurement::from_record(&r).download, None);
    r.timing.network = Some(Box::new(NetworkTiming {
        revalidated: true,
        download_bytes: Some(0),
        reused: Some(true),
        ..Default::default()
    }));
    let hot = Measurement::from_record(&r);
    assert_eq!(hot.download, Some(0));
    assert!(hot.revalidated && !hot.truncated && !hot.missing);
    assert_eq!(decoded_size(&r), None);
    store.add_traffic_record(TrafficRecord::Proxy(r));
    store.add_traffic_record(proxy("evict", LIMIT + 1));
    let cold = &store.cold_summaries()[0];
    assert_eq!(cold.response_size, Some(0));
    assert_eq!(cold.measurement.download, Some(0));
    assert_eq!(cold.measurement.phases[2..5], [None; 3]);
    assert!(cold.measurement.revalidated && !cold.measurement.missing);
    assert_eq!(
        decoded_size(store.get_by_id("conditional").unwrap().as_proxy().unwrap()),
        None
    );
    Ok(())
}
