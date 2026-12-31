use anyhow::{Context, Result};
use qianlier::model::traffic::{RawTraffic, TrafficListRecord, TrafficRecord, TrafficStore};
use std::collections::HashSet;

fn packet(timestamp: i64, sequence: u8) -> RawTraffic {
    RawTraffic {
        timestamp,
        source: "localhost".into(),
        destination: "example.test".into(),
        protocol: "UDP".into(),
        size: 1,
        metadata: [("sequence".into(), sequence.to_string())].into(),
        raw_bytes: vec![sequence],
        captured_length: 1,
        truncated: false,
        layers: Vec::new(),
    }
}

fn capture(store: &TrafficStore, id: &str) -> Result<RawTraffic> {
    let detail = store.get_by_id(id).context("missing capture detail")?;
    assert_eq!(TrafficListRecord::from_record(&detail).id, id);
    let TrafficRecord::Capture(raw) = detail else {
        anyhow::bail!("expected a Capture record for {id}");
    };
    Ok(raw)
}

#[test]
fn identical_arrivals_have_distinct_stable_ids_even_after_clear() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), false, false);
    for _ in 0..32 {
        store.add_traffic_record(TrafficRecord::Capture(packet(42, 7)));
    }
    let rows = store.list_records();
    assert_eq!(rows.len(), 32);
    let ids: HashSet<_> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids.len(), rows.len());
    for (row, again) in rows.iter().zip(store.list_records()) {
        assert!(row.id.starts_with("raw_42_"));
        assert_eq!(row.id, again.id);
        assert_eq!(capture(&store, &row.id)?.raw_bytes, [7]);
    }

    let previous = capture(&store, &rows[0].id)?;
    store.clear()?;
    store.add_traffic_record(TrafficRecord::Capture(previous));
    assert_eq!(store.len(), 1);
    assert!(!ids.contains(store.list_records()[0].id.as_str()));
    assert!(ids.iter().all(|id| store.get_by_id(id).is_none()));
    Ok(())
}

#[test]
fn list_is_newest_arrival_first_regardless_of_timestamp_or_packet_sequence() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), false, false);
    let mut arrivals = Vec::new();
    for (timestamp, sequence) in [(30, 4), (10, 2), (30, 1), (20, 3)] {
        store.add_traffic_record(TrafficRecord::Capture(packet(timestamp, sequence)));
        arrivals.push((store.list_records()[0].id.clone(), timestamp, sequence));
    }
    let rows = store.list_records();
    assert_eq!(rows.len(), arrivals.len());
    for (row, (id, timestamp, sequence)) in rows.iter().zip(arrivals.into_iter().rev()) {
        assert_eq!(row.id, id);
        let raw = capture(&store, &id)?;
        assert_eq!(raw.timestamp, timestamp);
        assert_eq!(raw.raw_bytes, [sequence]);
        assert_eq!(raw.metadata["sequence"], sequence.to_string());
        assert_eq!(
            row.raw.as_ref().context("missing list packet")?.raw_bytes,
            raw.raw_bytes
        );
    }
    Ok(())
}

#[test]
fn count_limit_spills_only_proxy_and_preserves_notes_and_surviving_packets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), false, true);
    let proxy = proxy::mock::create_mock_traffic_records()
        .into_iter()
        .next()
        .context("missing proxy fixture")?;
    let proxy_id = proxy.id.clone();
    let record = TrafficRecord::Proxy(Box::new(proxy));
    store.add_traffic_record(record.clone());
    store.add_traffic_record(record);
    assert_eq!(store.len(), 1);
    store.update_notes(&proxy_id, "hot".into())?;

    store.add_traffic_record(TrafficRecord::Capture(packet(20, 1)));
    let first = store.list_records()[0].id.clone();
    store.add_traffic_record(TrafficRecord::Capture(packet(10, 2)));
    let second = store.list_records()[0].id.clone();
    assert!(store.update_notes(&first, "invalid".into()).is_err());

    const HOT_LIMIT: usize = 5_000;
    for _ in 2..HOT_LIMIT {
        store.add_traffic_record(TrafficRecord::Capture(packet(20, 3)));
    }
    assert_eq!(store.hot_len(), HOT_LIMIT);
    assert_eq!(store.cold_summaries().len(), 1);
    assert_eq!(store.cold_summaries()[0].id, proxy_id);
    assert_eq!(capture(&store, &first)?.raw_bytes, [1]);
    let notes = |store: &TrafficStore| -> Result<Option<String>> {
        let detail = store.get_by_id(&proxy_id).context("missing cold proxy")?;
        Ok(detail
            .as_proxy()
            .context("expected proxy")?
            .metadata
            .notes
            .clone())
    };
    assert_eq!(notes(&store)?.as_deref(), Some("hot"));
    store.update_notes(&proxy_id, "cold".into())?;
    store.add_traffic_record(TrafficRecord::Capture(packet(20, 1)));
    assert!(store.get_by_id(&first).is_none());
    assert_eq!(capture(&store, &second)?.raw_bytes, [2]);
    let rows = store.list_records();
    assert_eq!(rows.len(), HOT_LIMIT + 1);
    assert!(rows.iter().all(|row| row.id != first));
    assert_eq!(rows[HOT_LIMIT - 1].id, second);
    assert_eq!(rows[HOT_LIMIT].id, proxy_id);
    assert_eq!(store.cold_summaries().len(), 1);
    assert_eq!(notes(&store)?.as_deref(), Some("cold"));
    Ok(())
}

#[test]
fn byte_limit_drops_old_capture_without_spilling_it() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), false, true);
    // The estimator uses retained capacity. Reserve without filling or copying
    // hundreds of MiB into the list or detail projection.
    const BUDGET: usize = 256 * 1024 * 1024;
    let large_packet = |sequence| {
        let mut raw = packet(42, sequence);
        raw.raw_bytes = Vec::with_capacity(BUDGET / 2);
        raw.raw_bytes.push(sequence);
        TrafficRecord::Capture(raw)
    };
    store.add_traffic_record(large_packet(1));
    let first = store.list_records()[0].id.clone();
    assert!(store.retained_bytes() > BUDGET / 2);
    store.add_traffic_record(large_packet(2));
    assert!(store.get_by_id(&first).is_none());
    assert_eq!(store.hot_len(), 1);
    assert!(store.retained_bytes() <= BUDGET);
    assert!(store.cold_summaries().is_empty());
    let id = store.list_records()[0].id.clone();
    assert_eq!(capture(&store, &id)?.raw_bytes, [2]);
    store.add_traffic_record(TrafficRecord::Capture(packet(10, 3)));
    assert_eq!(capture(&store, &id)?.raw_bytes, [2]);
    Ok(())
}

#[test]
fn full_persistence_does_not_restore_capture_packets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut store = TrafficStore::new_in(dir.path(), true, true);
    store.add_traffic_record(TrafficRecord::Capture(packet(42, 1)));
    let id = store.list_records()[0].id.clone();
    assert_eq!(capture(&store, &id)?.raw_bytes, [1]);
    drop(store);

    let restored = TrafficStore::new_in(dir.path(), true, true);
    assert!(restored.is_empty());
    assert!(restored.get_by_id(&id).is_none());
    Ok(())
}
