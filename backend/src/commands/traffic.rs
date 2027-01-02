use crate::model::traffic::{ClearResult, ClearScope, RecoveryCopy};
use crate::state::AppState;
use tracing::warn;

fn log_traffic_timing(command: &str, stage: &str, elapsed: std::time::Duration, count: usize) {
    let elapsed_ms = elapsed.as_millis();
    tracing::info!(
        target: "qianlier_startup",
        command,
        stage,
        elapsed_ms,
        count,
        "startup.backend.{command}.{stage} elapsed_ms={elapsed_ms} count={count}"
    );
    eprintln!("startup.backend.{command}.{stage} elapsed_ms={elapsed_ms} count={count}");
}

async fn save_annotations_for_identity(
    store: &tokio::sync::Mutex<crate::model::traffic::TrafficStore>,
    storage: Option<&proxy::TrafficStorage>,
    generation: u64,
    id: &str,
    tags: Option<Vec<String>>,
    notes: Option<String>,
    instance: Option<proxy::RecordInstance>,
) -> Result<(), String> {
    save_annotations_for_identity_after_commit(
        store,
        storage,
        generation,
        id,
        tags,
        notes,
        instance,
        || async {},
    )
    .await
}

async fn save_annotations_for_identity_after_commit<F, Fut>(
    store: &tokio::sync::Mutex<crate::model::traffic::TrafficStore>,
    storage: Option<&proxy::TrafficStorage>,
    generation: u64,
    id: &str,
    tags: Option<Vec<String>>,
    notes: Option<String>,
    instance: Option<proxy::RecordInstance>,
    after_commit: F,
) -> Result<(), String>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let defer_snapshot = storage.is_some() && instance.is_some();
    let commit_store = || {
        let mut current = store.try_lock().map_err(|_| {
            proxy::ProxyError::StorageError("traffic store is busy; retry save".into())
        })?;
        let record = current
            .get_by_id(id)
            .and_then(|record| record.as_proxy().cloned())
            .ok_or_else(|| proxy::ProxyError::StorageError("session expired".into()))?;
        if current.proxy_instance(id) != instance {
            return Err(proxy::ProxyError::StorageError(
                "record instance changed".into(),
            ));
        }
        let old_tags = tags.as_ref().map(|_| record.metadata.tags.clone());
        let old_notes = notes
            .as_ref()
            .map(|_| record.metadata.notes.clone().unwrap_or_default());
        let update = if defer_snapshot {
            current.update_annotations_for_identity_deferred_snapshot(
                generation,
                id,
                instance,
                tags.clone(),
                notes.clone(),
            )
        } else {
            current.update_annotations_for_identity(
                generation,
                id,
                instance,
                tags.clone(),
                notes.clone(),
            )
        };
        update.map_err(|error| proxy::ProxyError::StorageError(error.to_string()))?;
        let id_owned = id.to_owned();
        let rollback = move || {
            let update = if defer_snapshot {
                current.update_annotations_for_identity_deferred_snapshot(
                    generation, &id_owned, instance, old_tags, old_notes,
                )
            } else {
                current.update_annotations_for_identity(
                    generation, &id_owned, instance, old_tags, old_notes,
                )
            };
            update.map_err(|error| proxy::ProxyError::StorageError(error.to_string()))
        };
        Ok(((), rollback))
    };

    match (storage, instance) {
        (Some(storage), Some(instance)) => {
            storage
                .update_annotations_for_instance_with_commit(
                    id,
                    instance,
                    tags.as_deref(),
                    notes
                        .as_deref()
                        .map(|notes| (!notes.is_empty()).then_some(notes)),
                    commit_store,
                )
                .await
                .map_err(|error| error.to_string())?;
            after_commit().await;
            store.lock().await.persist_if_enabled();
            Ok(())
        }
        _ => {
            let ((), rollback) = commit_store().map_err(|error| error.to_string())?;
            drop(rollback);
            Ok(())
        }
    }
}

async fn save_notes_for_identity(
    store: &tokio::sync::Mutex<crate::model::traffic::TrafficStore>,
    storage: Option<&proxy::TrafficStorage>,
    generation: u64,
    id: &str,
    notes: String,
    instance: Option<proxy::RecordInstance>,
) -> Result<(), String> {
    save_annotations_for_identity(store, storage, generation, id, None, Some(notes), instance).await
}

pub async fn get_traffic_records(
    state: &AppState,
) -> Result<Vec<crate::model::traffic::TrafficListRecord>, String> {
    let command_start = std::time::Instant::now();
    let lock_start = std::time::Instant::now();
    let store = state.traffic_store.lock().await;
    log_traffic_timing(
        "get_traffic_records",
        "lock_acquired",
        lock_start.elapsed(),
        store.len(),
    );

    let project_start = std::time::Instant::now();
    let records = store.list_records();
    log_traffic_timing(
        "get_traffic_records",
        "summaries_projected",
        project_start.elapsed(),
        records.len(),
    );
    drop(store);
    log_traffic_timing(
        "get_traffic_records",
        "complete",
        command_start.elapsed(),
        records.len(),
    );
    Ok(records)
}

pub async fn get_traffic_detail(
    state: &AppState,
    id: String,
) -> Result<Option<crate::model::traffic::TrafficRecord>, String> {
    let command_start = std::time::Instant::now();
    let lock_start = std::time::Instant::now();
    let store = state.traffic_store.lock().await;
    log_traffic_timing(
        "get_traffic_detail",
        "lock_acquired",
        lock_start.elapsed(),
        store.len(),
    );
    let detail = store.get_by_id(&id);
    log_traffic_timing(
        "get_traffic_detail",
        "complete",
        command_start.elapsed(),
        usize::from(detail.is_some()),
    );
    Ok(detail)
}

/// None exports hot Proxy records only. An explicit list (even empty)
/// exports only those IDs, including visible cold rows, once per ID.
pub async fn export_traffic_har(
    state: &AppState,
    ids: Option<Vec<String>>,
) -> Result<String, String> {
    export_traffic_har_inner(state, ids, None).await
}

pub async fn export_traffic_har_at_revision(
    state: &AppState,
    ids: Vec<String>,
    generation: u64,
    change_revision: u64,
) -> Result<String, String> {
    export_traffic_har_inner(state, Some(ids), Some((generation, change_revision))).await
}

async fn export_traffic_har_inner(
    state: &AppState,
    ids: Option<Vec<String>>,
    expected: Option<(u64, u64)>,
) -> Result<String, String> {
    use std::collections::HashSet;
    if ids
        .as_ref()
        .is_some_and(|ids| ids.len() > proxy::har::MAX_HAR_ENTRIES)
    {
        return Err("HAR selection exceeds 5000 IDs".into());
    }
    let mut wanted = ids
        .as_ref()
        .map(|ids| ids.iter().map(String::as_str).collect::<HashSet<_>>());
    let snapshot = {
        let store = state.traffic_store.lock().await;
        if expected.is_some_and(|(generation, change)| {
            store.generation() != generation || store.change_revision() != change
        }) {
            return Err("Traffic changed while the export range was open".into());
        }
        let mut records = store
            .hot_records()
            .iter()
            .filter(|record| {
                let Some(ids) = &mut wanted else {
                    return record.as_proxy().is_some();
                };
                if let Some(id) = crate::model::traffic::record_id(record) {
                    ids.remove(id) && record.as_proxy().is_some()
                } else {
                    // VPN rows have a display ID only. Never page them from disk.
                    let summary = crate::model::traffic::TrafficListRecord::from_record(record);
                    ids.remove(summary.id.as_str());
                    false
                }
            })
            .cloned()
            .collect::<Vec<_>>();
        if let (Some(ids), Some(remaining)) = (&ids, &mut wanted) {
            for id in ids {
                if !remaining.remove(id.as_str()) {
                    continue;
                }
                if !store.cold_summaries().iter().any(|row| row.id == *id) {
                    return Err("Selected HAR record is no longer available".into());
                }
                let record = store
                    .get_by_id(id)
                    .ok_or("Cannot load selected HAR record")?;
                if let crate::model::traffic::TrafficRecord::Proxy(record) = record {
                    records.push(std::sync::Arc::new(
                        crate::model::traffic::TrafficRecord::Proxy(record),
                    ));
                }
            }
            if !remaining.is_empty() {
                return Err("Selected HAR record is no longer available".into());
            }
        }
        records
    };
    let mut writer = proxy::har::HarWriter::new().map_err(|e| e.to_string())?;
    for row in snapshot {
        if let Some(record) = row.as_proxy() {
            writer.push(record).map_err(|e| e.to_string())?;
        }
    }
    writer.finish().map_err(|e| e.to_string())
}

/// Only called for the file selected in the native open dialog. Limit the
/// actual read even if the file grows after the metadata check.
pub async fn import_traffic_har_file(
    state: &AppState,
    path: std::path::PathBuf,
) -> Result<usize, String> {
    use tokio::io::AsyncReadExt;
    let limit = proxy::har::MAX_HAR_BYTES as u64;
    let meta = tokio::fs::symlink_metadata(&path)
        .await
        .map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("Select a regular HAR file".into());
    }
    if meta.len() > limit {
        return Err("HAR exceeds 64 MiB".into());
    }
    let file = tokio::fs::File::open(path)
        .await
        .map_err(|e| e.to_string())?;
    let mut content = String::new();
    file.take(limit + 1)
        .read_to_string(&mut content)
        .await
        .map_err(|e| e.to_string())?;
    import_traffic_har(state, content).await
}

/// Validate the entire document before mutating the store.
pub async fn import_traffic_har(state: &AppState, content: String) -> Result<usize, String> {
    let limit = {
        let settings = state.settings.lock().await;
        if settings.capture_body {
            settings.max_body_capture_size
        } else {
            0
        }
    };
    let imported = tokio::task::spawn_blocking(move || {
        proxy::har::import_har_with_body_limit(&content, limit)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|error| {
        warn!(target: "qianlier_ipc", command = "import_traffic_har", %error, "ipc.command.failed");
        error.to_string()
    })?;
    let count = imported.len();
    let records = imported
        .into_iter()
        .map(|record| crate::model::traffic::TrafficRecord::Proxy(Box::new(record)));
    let mut store = state.traffic_store.lock().await;
    store.add_traffic_records(records);
    tracing::info!(
        target: "qianlier_ipc",
        command = "import_traffic_har",
        count,
        "ipc.command.complete"
    );
    Ok(count)
}

/// Compatibility entry point for callers limited to a unit/string result.
/// Native callers use the typed receipt so a warning never gates invalidation.
pub async fn clear_traffic(state: &AppState) -> Result<(), String> {
    let receipt = clear_traffic_result(state)
        .await
        .map_err(|error| error.to_string())?;
    if receipt.recovery_copy() != RecoveryCopy::None {
        return Err(
            "Clear committed. A private recovery copy remains. Do not repeat the clear.".into(),
        );
    }
    Ok(())
}

pub async fn clear_traffic_result(state: &AppState) -> ClearResult {
    clear_traffic_with_scope(state, None).await
}

pub(crate) async fn clear_traffic_with_scope(
    state: &AppState,
    scope: Option<ClearScope>,
) -> ClearResult {
    let storage = state.service.lock().await.proxy_storage();
    let clear_store = || async {
        let mut store = state.traffic_store.lock().await;
        match scope {
            Some(expected) => store.clear_if_unchanged(expected),
            None => store.clear(),
        }
    };
    let result = if let Some(storage) = storage {
        storage.clear_dataset(clear_store).await
    } else {
        clear_store().await
    };
    match &result {
        Err(error) => tracing::warn!(
            target: "qianlier_ipc", command = "clear_traffic",
            kind = ?error.kind(), generation = error.generation(),
            recovery_copy = ?error.recovery_copy(),
            "ipc.command.failed"
        ),
        Ok(commit) if commit.recovery_copy() != RecoveryCopy::None => tracing::warn!(
            target: "qianlier_ipc", command = "clear_traffic",
            generation = commit.generation(), recovery_copy = ?commit.recovery_copy(), "clear.committed.recovery_copy_pending"
        ),
        Ok(_) => {}
    }
    result
}

/// Save tags for the editor's captured dataset generation through the same
/// instance-checked storage and Store commit path as notes.
pub async fn update_traffic_tags_for_generation(
    state: &AppState,
    generation: u64,
    id: String,
    tags: Vec<String>,
    instance: Option<proxy::RecordInstance>,
) -> Result<(), String> {
    let storage = state.service.lock().await.proxy_storage();
    save_annotations_for_identity(
        &state.traffic_store,
        storage.as_deref(),
        generation,
        &id,
        Some(tags),
        None,
        instance,
    )
    .await
    .map_err(|error| {
        warn!(target: "qianlier_ipc", command = "update_traffic_tags", %id, %error, "ipc.command.failed");
        error
    })
}

/// Save notes for the editor's captured dataset generation while preserving
/// the existing ProxyStorage-first write order and error behavior.
pub async fn update_traffic_notes_for_generation(
    state: &AppState,
    generation: u64,
    id: String,
    notes: String,
    instance: Option<proxy::RecordInstance>,
) -> Result<(), String> {
    let storage = state.service.lock().await.proxy_storage();
    save_notes_for_identity(
        &state.traffic_store,
        storage.as_deref(),
        generation,
        &id,
        notes,
        instance,
    )
        .await
        .map_err(|error| {
            warn!(target: "qianlier_ipc", command = "update_traffic_notes", %id, %error, "ipc.command.failed");
            error.to_string()
        })
}

pub async fn filter_traffic(
    state: &AppState,
    filter: crate::model::traffic::TrafficFilter,
) -> Result<Vec<crate::model::traffic::TrafficListRecord>, String> {
    let command_start = std::time::Instant::now();
    let lock_start = std::time::Instant::now();
    let store = state.traffic_store.lock().await;
    log_traffic_timing(
        "filter_traffic",
        "lock_acquired",
        lock_start.elapsed(),
        store.len(),
    );
    let filter_start = std::time::Instant::now();
    let filtered: Vec<crate::model::traffic::TrafficListRecord> = {
        // Cold rows are already body-less summaries; build a combined slice
        // (hot projected first, then cold) and filter at the summary level.
        let mut summaries = store.list_records();
        summaries.retain(|record| filter.matches_summary(record));
        summaries
    };
    log_traffic_timing(
        "filter_traffic",
        "filtered",
        filter_start.elapsed(),
        filtered.len(),
    );
    let project_start = std::time::Instant::now();
    let records = filtered;
    log_traffic_timing(
        "filter_traffic",
        "projected",
        project_start.elapsed(),
        records.len(),
    );
    drop(store);
    log_traffic_timing(
        "filter_traffic",
        "complete",
        command_start.elapsed(),
        records.len(),
    );
    Ok(records)
}

#[cfg(test)]
mod annotation_identity_tests {
    use super::*;
    use crate::model::traffic::{TrafficPublication, TrafficRecord as StoreRecord, TrafficStore};
    use std::collections::HashMap;

    fn clear_test_state(
        dir: &std::path::Path,
        full_persistence: bool,
        body_spill: bool,
    ) -> AppState {
        let (traffic_tx, _) = tokio::sync::broadcast::channel(8);
        let service = crate::service::Service::new(
            crate::settings::NetworkMode::Proxy,
            traffic_tx.clone(),
            tokio::sync::broadcast::channel(8).0,
        );
        AppState::new(
            TrafficStore::new_in(dir, full_persistence, body_spill),
            service,
            crate::settings::DaoSettings {
                full_persistence,
                body_spill_enabled: body_spill,
                ..Default::default()
            },
            traffic_tx,
            crate::service::system_proxy::SystemProxyManager::for_clear_command_test(),
        )
    }

    const REOPEN_TEST_NAME: &str = "commands::traffic::annotation_identity_tests::file_backed_annotations_survive_process_reopen";
    const REOPEN_ROOT_ENV: &str = "QIANLIER_STORE_REOPEN_ROOT";
    const REOPEN_STAGE_ENV: &str = "QIANLIER_STORE_REOPEN_STAGE";
    const REOPEN_RECORD_ID: &str = "cross-process-shared-synthetic-id";
    const REOPEN_WRITER_COMPLETE: &str = "QIANLIER_REOPEN_WRITER_COMPLETE";
    const REOPEN_READER_COMPLETE: &str = "QIANLIER_REOPEN_READER_COMPLETE";

    fn record(id: &str, path: &str) -> StoreRecord {
        let request = proxy::RequestRecord {
            method: "GET".into(),
            uri: format!("https://example.test{path}"),
            scheme: Some("https".into()),
            host: Some("example.test".into()),
            path: path.into(),
            query: None,
            headers: HashMap::new(),
            body: None,
            content_type: None,
            content_length: None,
        };
        let mut record = proxy::TrafficRecord::new(
            request,
            "127.0.0.1:10001".parse().expect("client address"),
            "127.0.0.1:443".parse().expect("server address"),
        );
        record.id = id.to_owned();
        StoreRecord::Proxy(Box::new(record))
    }

    fn storage_at(path: &std::path::Path) -> proxy::TrafficStorage {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime")
            .block_on(proxy::TrafficStorage::new(proxy::StorageConfig {
                enabled: true,
                storage_path: path.to_owned(),
                retention_days: 7,
                max_records: 16,
            }))
            .expect("open isolated file-backed SQLite storage")
    }

    fn run_reopen_child(stage: &str, root: &std::path::Path) -> std::process::Output {
        std::process::Command::new(std::env::current_exe().expect("test executable path"))
            .args(["--exact", REOPEN_TEST_NAME, "--nocapture"])
            .env(REOPEN_STAGE_ENV, stage)
            .env(REOPEN_ROOT_ENV, root)
            .output()
            .expect("launch isolated test child")
    }

    fn assert_reopen_phase_marker(output: &std::process::Output, expected: &str) {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let markers = [REOPEN_WRITER_COMPLETE, REOPEN_READER_COMPLETE];
        assert!(
            stdout.lines().all(|line| !markers.contains(&line)),
            "phase completion marker must be a standalone stderr line"
        );
        for marker in markers {
            let count = stderr.lines().filter(|line| *line == marker).count();
            assert_eq!(
                count,
                if marker == expected { 1 } else { 0 },
                "expected exactly one {expected} completion marker and no wrong-phase marker; stderr: {stderr}"
            );
        }
    }

    #[test]
    fn file_backed_annotations_survive_process_reopen() {
        let stage = std::env::var(REOPEN_STAGE_ENV).ok();
        if let Some(stage) = stage {
            let root = std::path::PathBuf::from(
                std::env::var_os(REOPEN_ROOT_ENV).expect("child root path"),
            );
            match stage.as_str() {
                "writer" => reopen_writer_process(&root),
                "reader" => reopen_reader_process(&root),
                other => panic!("unexpected child stage {other}"),
            }
            return;
        }

        let base =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/store-reopen");
        std::fs::create_dir_all(&base).expect("create synthetic-data parent directory");
        let root = tempfile::Builder::new()
            .prefix(&format!("run-{}-", std::process::id()))
            .tempdir_in(&base)
            .expect("create unique synthetic-data root");
        println!(
            "phase=orchestrator pid={} root={}",
            std::process::id(),
            root.path().display()
        );

        let writer = run_reopen_child("writer", root.path());
        println!("phase=writer-child exit={:?}", writer.status.code());
        print!("{}", String::from_utf8_lossy(&writer.stdout));
        eprint!("{}", String::from_utf8_lossy(&writer.stderr));
        assert!(
            writer.status.success(),
            "writer child failed: {:?}",
            writer.status
        );
        assert_reopen_phase_marker(&writer, REOPEN_WRITER_COMPLETE);

        let reader = run_reopen_child("reader", root.path());
        println!("phase=reader-child exit={:?}", reader.status.code());
        print!("{}", String::from_utf8_lossy(&reader.stdout));
        eprint!("{}", String::from_utf8_lossy(&reader.stderr));
        assert!(
            reader.status.success(),
            "reader child failed: {:?}",
            reader.status
        );
        assert_reopen_phase_marker(&reader, REOPEN_READER_COMPLETE);
        root.close()
            .unwrap_or_else(|error| panic!("remove synthetic-data root: {error}"));
    }

    fn require_reopen_record(
        result: proxy::ProxyResult<Option<proxy::TrafficRecord>>,
        context: &str,
    ) -> proxy::TrafficRecord {
        let record = result
            .unwrap_or_else(|error| panic!("{context} SQLite read failed: {error}"))
            .unwrap_or_else(|| panic!("{context} missing record {REOPEN_RECORD_ID}"));
        assert_eq!(record.id, REOPEN_RECORD_ID, "{context} wrong record ID");
        record
    }

    fn reopen_writer_process(root: &std::path::Path) {
        use crate::model::traffic::TrafficRecord;

        println!("phase=writer pid={}", std::process::id());
        let a_dir = root.join("store-A");
        let b_dir = root.join("store-B");
        std::fs::create_dir_all(&a_dir).expect("create A data directory");
        std::fs::create_dir_all(&b_dir).expect("create B data directory");
        let storage_a = storage_at(&a_dir);
        let storage_b = storage_at(&b_dir);
        let instance_a = proxy::TrafficStorage::new_record_instance().expect("A identity");
        let instance_b = proxy::TrafficStorage::new_record_instance().expect("B identity");

        let mut proxy_a = match record(REOPEN_RECORD_ID, "/alpha-origin-A") {
            TrafficRecord::Proxy(record) => *record,
            _ => unreachable!("record helper returns Proxy"),
        };
        proxy_a.request.host = Some("alpha-A.example.test".into());
        proxy_a.metadata.notes = Some("A initial durable note".into());
        proxy_a.metadata.tags = vec!["A initial durable tag".into()];
        let mut proxy_b = match record(REOPEN_RECORD_ID, "/bravo-origin-B") {
            TrafficRecord::Proxy(record) => *record,
            _ => unreachable!("record helper returns Proxy"),
        };
        proxy_b.request.host = Some("bravo-B.example.test".into());
        proxy_b.metadata.notes = Some("B initial durable note".into());
        proxy_b.metadata.tags = vec!["B initial durable tag".into()];

        for (storage, record, instance) in [
            (&storage_a, &proxy_a, instance_a),
            (&storage_b, &proxy_b, instance_b),
        ] {
            assert!(
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("save runtime")
                    .block_on(async {
                        storage
                            .reserve_record_instance(REOPEN_RECORD_ID, instance)
                            .await
                    })
                    .expect("reserve record identity")
            );
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("save runtime")
                .block_on(storage.save_with_instance(record, instance))
                .expect("write initial record to SQLite");
        }
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("annotation runtime")
            .block_on(async {
                storage_a
                    .update_notes_for_instance(
                        REOPEN_RECORD_ID,
                        instance_a,
                        Some("A initial durable note"),
                    )
                    .await?;
                storage_a
                    .update_tags_for_instance(
                        REOPEN_RECORD_ID,
                        instance_a,
                        &["A initial durable tag".to_owned()],
                    )
                    .await?;
                storage_b
                    .update_notes_for_instance(
                        REOPEN_RECORD_ID,
                        instance_b,
                        Some("B initial durable note"),
                    )
                    .await?;
                storage_b
                    .update_tags_for_instance(
                        REOPEN_RECORD_ID,
                        instance_b,
                        &["B initial durable tag".to_owned()],
                    )
                    .await?;
                Ok::<(), proxy::ProxyError>(())
            })
            .expect("seed different authoritative values in A and B");

        let mut session_a = TrafficStore::new_in(&a_dir, true, false);
        session_a.add_publication(TrafficPublication::tracked(
            TrafficRecord::Proxy(Box::new(proxy_a)),
            Some(instance_a),
            &session_a.publication_epoch(),
        ));
        let mut current_store = TrafficStore::new_in(&b_dir, true, false);
        current_store.add_publication(TrafficPublication::tracked(
            TrafficRecord::Proxy(Box::new(proxy_b)),
            Some(instance_b),
            &current_store.publication_epoch(),
        ));
        let generation = current_store.generation();
        let current_store = tokio::sync::Mutex::new(current_store);

        let stale_result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("stale-save runtime")
            .block_on(save_annotations_for_identity(
                &current_store,
                Some(&storage_a),
                generation,
                REOPEN_RECORD_ID,
                Some(vec!["A late overwrite tag".into()]),
                Some("A late overwrite note".into()),
                Some(instance_a),
            ));
        assert!(
            stale_result.is_err(),
            "late A save must be rejected by current Store identity"
        );
        println!("assertion=late-A-write-rejected result=error");

        let b_result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("B-save runtime")
            .block_on(save_annotations_for_identity(
                &current_store,
                Some(&storage_b),
                generation,
                REOPEN_RECORD_ID,
                Some(vec!["B committed tag".into()]),
                Some("B committed note".into()),
                Some(instance_b),
            ));
        assert!(b_result.is_ok(), "explicit B save must commit");
        println!("assertion=B-explicit-save-committed result=ok");

        let a_sql = storage_at(&a_dir);
        let b_sql = storage_at(&b_dir);
        let (a_saved, b_saved) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("post-save verification runtime")
            .block_on(async {
                (
                    a_sql.get(REOPEN_RECORD_ID).await,
                    b_sql.get(REOPEN_RECORD_ID).await,
                )
            });
        let a_saved = require_reopen_record(a_saved, "writer A");
        let b_saved = require_reopen_record(b_saved, "writer B");
        assert_eq!(
            a_saved.metadata.notes.as_deref(),
            Some("A initial durable note")
        );
        assert_eq!(a_saved.metadata.tags, vec!["A initial durable tag"]);
        assert_eq!(b_saved.metadata.notes.as_deref(), Some("B committed note"));
        assert_eq!(b_saved.metadata.tags, vec!["B committed tag"]);
        assert_eq!(a_saved.request.path, "/alpha-origin-A");
        assert_eq!(b_saved.request.path, "/bravo-origin-B");
        println!("assertion=writer-SQL-A-and-B-values-verified result=ok");
        println!(
            "assertion=B-session-snapshot-written path={}",
            b_dir.join("session_store.json").display()
        );
        drop(current_store);
        drop(storage_a);
        drop(storage_b);
        drop(a_sql);
        drop(b_sql);
        println!("phase=writer-natural-return pid={}", std::process::id());
        eprintln!("{REOPEN_WRITER_COMPLETE}");
    }

    fn reopen_reader_process(root: &std::path::Path) {
        use crate::model::traffic::TrafficRecord;

        println!("phase=reader pid={}", std::process::id());
        let a_dir = root.join("store-A");
        let b_dir = root.join("store-B");
        for db in [
            a_dir.join(proxy::STORAGE_DB_NAME),
            b_dir.join(proxy::STORAGE_DB_NAME),
        ] {
            let metadata = std::fs::metadata(&db).expect("SQLite file exists after writer exit");
            println!(
                "assertion=sqlite-file-present path={} bytes={}",
                db.display(),
                metadata.len()
            );
            assert!(metadata.len() > 0);
        }

        let storage_a = storage_at(&a_dir);
        let storage_b = storage_at(&b_dir);
        let (a, b) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("fresh-reader runtime")
            .block_on(async {
                (
                    storage_a.get(REOPEN_RECORD_ID).await,
                    storage_b.get(REOPEN_RECORD_ID).await,
                )
            });
        let a = require_reopen_record(a, "reader A");
        let b = require_reopen_record(b, "reader B");
        assert_eq!(a.request.path, "/alpha-origin-A");
        assert_eq!(a.request.host.as_deref(), Some("alpha-A.example.test"));
        assert_eq!(a.metadata.notes.as_deref(), Some("A initial durable note"));
        assert_eq!(a.metadata.tags, vec!["A initial durable tag"]);
        assert_eq!(b.request.path, "/bravo-origin-B");
        assert_eq!(b.request.host.as_deref(), Some("bravo-B.example.test"));
        assert_eq!(b.metadata.notes.as_deref(), Some("B committed note"));
        assert_eq!(b.metadata.tags, vec!["B committed tag"]);
        println!("assertion=fresh-process-production-SQL-reader-A-and-B result=ok");

        let session_a = TrafficStore::new_in(&a_dir, true, false);
        let session_b = TrafficStore::new_in(&b_dir, true, false);
        let a_session = session_a
            .get_by_id(REOPEN_RECORD_ID)
            .expect("A optional session snapshot record");
        let b_session = session_b
            .get_by_id(REOPEN_RECORD_ID)
            .expect("B optional session snapshot record");
        assert!(
            matches!(&a_session, TrafficRecord::Proxy(record) if record.request.path == "/alpha-origin-A")
        );
        assert!(
            matches!(&b_session, TrafficRecord::Proxy(record) if record.request.path == "/bravo-origin-B" && record.metadata.notes.as_deref() == Some("B committed note") && record.metadata.tags == vec!["B committed tag"])
        );
        println!(
            "assertion=optional-session-snapshots-read-separately A={} B={} result=ok",
            session_a.len(),
            session_b.len()
        );
        println!("assertion=active-list-recovery-is-session-snapshot-only result=recorded");
        println!(
            "phase=reader-assertions-complete pid={}",
            std::process::id()
        );
        eprintln!("{REOPEN_READER_COMPLETE}");
    }

    #[tokio::test]
    async fn stale_clear_scope_rejects_same_count_changes_before_any_snapshot_work() {
        use crate::model::traffic::ClearFailureKind;
        let dir = tempfile::tempdir().expect("isolated clear scope");
        let state = clear_test_state(dir.path(), true, true);
        let id = "scope-reuse";
        let (expected, actual) = {
            let mut store = state.traffic_store.lock().await;
            store.add_traffic_record(record(id, "/first"));
            let expected = store.clear_scope();
            store.add_traffic_record(record(id, "/second"));
            store.fail_clear_snapshot_replace_once();
            (expected, store.clear_scope())
        };
        assert_eq!(expected.record_count(), actual.record_count());
        assert_eq!(expected.generation(), actual.generation());
        assert_ne!(expected.change_revision(), actual.change_revision());
        let path = dir.path().join(crate::model::traffic::SESSION_STORE_FILE);
        let snapshot = std::fs::read(&path).unwrap();
        let rejected = clear_traffic_with_scope(&state, Some(expected))
            .await
            .expect_err("stale");
        assert_eq!(rejected.kind(), ClearFailureKind::ScopeChanged);
        assert_eq!(state.traffic_store.lock().await.clear_scope(), actual);
        assert_eq!(std::fs::read(&path).unwrap(), snapshot);
        // Stale confirmation did not even consume the injected write fault.
        assert_eq!(
            clear_traffic_with_scope(&state, Some(actual))
                .await
                .unwrap_err()
                .kind(),
            ClearFailureKind::ReplaceSnapshot
        );
        assert_eq!(std::fs::read(&path).unwrap(), snapshot);
        let mut store = state.traffic_store.lock().await;
        let fresh = store.clear_scope();
        store.clear_if_unchanged(fresh).unwrap();
        store.add_traffic_record(record(id, "/next-generation"));
        let next = store.clear_scope();
        assert_eq!(
            store.clear_if_unchanged(actual).unwrap_err().kind(),
            ClearFailureKind::ScopeChanged
        );
        assert_eq!(store.clear_scope(), next);
        assert_eq!(
            store
                .get_by_id(id)
                .unwrap()
                .as_proxy()
                .unwrap()
                .request
                .path,
            "/next-generation"
        );
    }

    #[tokio::test]
    async fn clear_restart_synthetic_full_persistence_control() {
        let dir = tempfile::tempdir().expect("test-only store directory");
        let state = clear_test_state(dir.path(), true, false);
        let id = "clear-control-synthetic";
        state
            .traffic_store
            .lock()
            .await
            .add_traffic_record(record(id, "/control"));
        let before =
            std::fs::read_to_string(dir.path().join(crate::model::traffic::SESSION_STORE_FILE))
                .expect("valid synthetic snapshot before clear");
        assert!(before.contains(id));

        let command_result = clear_traffic(&state).await;
        let memory_rows_after_command = state.traffic_store.lock().await.list_records();
        drop(state);
        let reopened = TrafficStore::new_in(dir.path(), true, false);

        assert_eq!(command_result, Ok(()));
        assert!(memory_rows_after_command.is_empty());
        assert!(reopened.list_records().is_empty());
        assert!(reopened.get_by_id(id).is_none());
    }

    #[cfg(feature = "test-support")]
    #[tokio::test]
    async fn successful_clear_restart_keeps_proxy_history_without_restoring_sessions() {
        let dir = tempfile::tempdir().expect("isolated clear/restart fixture");
        let state = clear_test_state(dir.path(), true, false);
        let id = "clear-restart-historical-proxy-row";
        let storage = std::sync::Arc::new(
            proxy::TrafficStorage::new(proxy::StorageConfig {
                enabled: true,
                storage_path: dir.path().to_owned(),
                retention_days: 7,
                max_records: 16,
            })
            .await
            .expect("open isolated file-backed SQLite storage"),
        );
        let instance = proxy::TrafficStorage::new_record_instance().expect("record identity");
        let history_record = match record(id, "/historical") {
            StoreRecord::Proxy(record) => *record,
            _ => panic!("proxy fixture must contain a proxy record"),
        };
        assert!(
            storage
                .reserve_record_instance(id, instance)
                .await
                .expect("reserve historical record identity")
        );
        storage
            .save_with_instance(&history_record, instance)
            .await
            .expect("write historical proxy SQL row");
        {
            let mut service = state.service.lock().await;
            service.set_proxy_storage_for_tests(Some(storage.clone()));
        }
        {
            let mut store = state.traffic_store.lock().await;
            let epoch = store.publication_epoch();
            store.add_publication(TrafficPublication::tracked(
                StoreRecord::Proxy(Box::new(history_record.clone())),
                Some(instance),
                &epoch,
            ));
        }

        let clear = clear_traffic_result(&state).await;
        assert!(clear.is_ok(), "ordinary clear should commit: {clear:?}");
        assert!(state.traffic_store.lock().await.is_empty());
        let database_path = dir.path().join("proxy_traffic.db");
        assert!(database_path.is_file(), "historical proxy database remains");

        drop(state);
        drop(storage);
        let reopened_sessions = TrafficStore::new_in(dir.path(), true, false);
        assert!(reopened_sessions.is_empty());
        assert!(reopened_sessions.get_by_id(id).is_none());
        let reopened_history = proxy::TrafficStorage::new(proxy::StorageConfig {
            enabled: true,
            storage_path: dir.path().to_owned(),
            retention_days: 7,
            max_records: 16,
        })
        .await
        .expect("reopen isolated file-backed SQLite storage");
        assert_eq!(reopened_history.count().await.expect("count history"), 1);
        let retained = reopened_history
            .get(id)
            .await
            .expect("read historical proxy row")
            .expect("historical proxy row remains after clear and restart");
        assert_eq!(retained.request.path, "/historical");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn clear_restart_snapshot_write_failure_preserves_state_and_retries() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("test-only store directory");
        let state = clear_test_state(dir.path(), true, false);
        let id = "clear-denied-snapshot-synthetic";
        let instance = proxy::TrafficStorage::new_record_instance().expect("synthetic identity");
        let (generation_before, epoch_before) = {
            let mut store = state.traffic_store.lock().await;
            let epoch = store.publication_epoch();
            store.add_publication(TrafficPublication::tracked(
                record(id, "/denied-snapshot"),
                Some(instance),
                &epoch,
            ));
            (store.generation(), epoch.capture())
        };
        let snapshot_path = dir.path().join(crate::model::traffic::SESSION_STORE_FILE);
        let original_snapshot = std::fs::read(&snapshot_path).expect("valid old snapshot");
        assert!(String::from_utf8_lossy(&original_snapshot).contains(id));
        let original_permissions = std::fs::metadata(dir.path())
            .expect("synthetic directory metadata")
            .permissions();
        let mut denied_permissions = original_permissions.clone();
        denied_permissions.set_mode(0o500);
        std::fs::set_permissions(dir.path(), denied_permissions)
            .expect("deny writes only in the synthetic directory");

        let command_result = clear_traffic(&state).await;
        let memory_rows_after_command = state.traffic_store.lock().await.list_records();
        std::fs::set_permissions(dir.path(), original_permissions)
            .expect("restore synthetic directory permissions");
        let snapshot_after_command = std::fs::read(&snapshot_path).expect("old snapshot remains");
        let reopened_after_failure = TrafficStore::new_in(dir.path(), true, false);
        assert_eq!(reopened_after_failure.list_records().len(), 1);
        assert!(reopened_after_failure.get_by_id(id).is_some());
        drop(reopened_after_failure);

        let clear_error = command_result.expect_err("snapshot failure reaches the command caller");
        assert!(clear_error.contains("prepare clear recovery snapshot; clear has not started"));
        assert!(clear_error.contains("create session recovery copy"));
        assert_eq!(memory_rows_after_command.len(), 1);
        {
            let store = state.traffic_store.lock().await;
            assert!(store.get_by_id(id).is_some());
            assert_eq!(store.proxy_instance(id), Some(instance));
            assert_eq!(store.generation(), generation_before);
            assert_eq!(store.publication_epoch().capture(), epoch_before);
        }
        assert_eq!(snapshot_after_command, original_snapshot);

        assert_eq!(clear_traffic(&state).await, Ok(()));
        {
            let store = state.traffic_store.lock().await;
            assert!(store.is_empty());
            assert!(store.generation() != generation_before);
            assert_eq!(store.proxy_instance(id), None);
        }
        drop(state);
        let reopened_after_retry = TrafficStore::new_in(dir.path(), true, false);
        assert!(reopened_after_retry.list_records().is_empty());
        assert!(reopened_after_retry.get_by_id(id).is_none());
    }

    #[tokio::test]
    async fn clear_restart_snapshot_replacement_failure_after_recovery_prebuild_preserves_state_and_retries()
     {
        let dir = tempfile::tempdir().expect("test-only store directory");
        let state = clear_test_state(dir.path(), true, false);
        let id = "clear-replacement-denied-synthetic";
        let instance = proxy::TrafficStorage::new_record_instance().expect("synthetic identity");
        let (generation_before, epoch_before) = {
            let mut store = state.traffic_store.lock().await;
            let epoch = store.publication_epoch();
            store.add_publication(TrafficPublication::tracked(
                record(id, "/replacement-denied"),
                Some(instance),
                &epoch,
            ));
            (store.generation(), epoch.capture())
        };
        let snapshot_path = dir.path().join(crate::model::traffic::SESSION_STORE_FILE);
        let preserved_snapshot = dir.path().join("session_store.preserved.json");
        let original_snapshot = std::fs::read(&snapshot_path).expect("valid old snapshot");
        assert!(String::from_utf8_lossy(&original_snapshot).contains(id));

        // A directory at the target blocks atomic replacement after the
        // recovery temp file was successfully created in the parent directory.
        std::fs::rename(&snapshot_path, &preserved_snapshot)
            .expect("move aside old snapshot in isolated fixture");
        std::fs::create_dir(&snapshot_path).expect("occupy only the snapshot target");
        let command_result = clear_traffic(&state).await;
        let memory_rows_after_command = state.traffic_store.lock().await.list_records();
        let clear_error = command_result.expect_err("snapshot replacement failure reaches caller");
        assert!(clear_error.contains("clear session snapshot; current sessions remain available"));
        assert!(clear_error.contains("replace session"));
        assert!(
            snapshot_path.is_dir(),
            "the obstruction remains until manual fixture cleanup"
        );
        assert_eq!(
            std::fs::read(&preserved_snapshot).expect("read untouched fixture snapshot"),
            original_snapshot,
        );
        assert_eq!(memory_rows_after_command.len(), 1);
        {
            let store = state.traffic_store.lock().await;
            assert_eq!(store.proxy_instance(id), Some(instance));
            assert_eq!(store.generation(), generation_before);
            assert_eq!(store.publication_epoch().capture(), epoch_before);
        }

        // This is explicit fixture cleanup and manual restoration. It is
        // separate from the later clear retry through the command entry point;
        // no automatic restoration is exercised or claimed by this fixture.
        std::fs::remove_dir(&snapshot_path).expect("remove snapshot target obstruction");
        std::fs::rename(&preserved_snapshot, &snapshot_path)
            .expect("restore old snapshot for reopen and retry");
        assert_eq!(
            std::fs::read(&snapshot_path).expect("old snapshot restored"),
            original_snapshot
        );
        let reopened_after_failure = TrafficStore::new_in(dir.path(), true, false);
        assert_eq!(reopened_after_failure.list_records().len(), 1);
        assert!(reopened_after_failure.get_by_id(id).is_some());
        drop(reopened_after_failure);
        {
            let store = state.traffic_store.lock().await;
            assert_eq!(store.proxy_instance(id), Some(instance));
            assert_eq!(store.generation(), generation_before);
            assert_eq!(store.publication_epoch().capture(), epoch_before);
        }

        assert_eq!(clear_traffic(&state).await, Ok(()));
        drop(state);
        let reopened_after_retry = TrafficStore::new_in(dir.path(), true, false);
        assert!(reopened_after_retry.list_records().is_empty());
        assert!(reopened_after_retry.get_by_id(id).is_none());
    }

    #[tokio::test]
    async fn clear_restart_injected_snapshot_replacement_boundary_preserves_state_and_retries() {
        let dir = tempfile::tempdir().expect("test-only store directory");
        let state = clear_test_state(dir.path(), true, false);
        let id = "clear-replacement-boundary-synthetic";
        let instance = proxy::TrafficStorage::new_record_instance().expect("synthetic identity");
        let (generation_before, epoch_before) = {
            let mut store = state.traffic_store.lock().await;
            let epoch = store.publication_epoch();
            store.add_publication(TrafficPublication::tracked(
                record(id, "/replacement-boundary"),
                Some(instance),
                &epoch,
            ));
            store.fail_clear_snapshot_replace_once();
            (store.generation(), epoch.capture())
        };
        let snapshot_path = dir.path().join(crate::model::traffic::SESSION_STORE_FILE);
        let original_snapshot = std::fs::read(&snapshot_path).expect("valid old snapshot");
        assert!(String::from_utf8_lossy(&original_snapshot).contains(id));

        let command_result = clear_traffic(&state).await;
        let clear_error = command_result.expect_err("injected boundary failure reaches caller");
        assert!(clear_error.contains("clear session snapshot; current sessions remain available"));
        assert!(clear_error.contains("replace session"));
        assert!(
            clear_error.contains("injected failure immediately before clear snapshot replacement")
        );
        assert_eq!(
            std::fs::read(&snapshot_path).expect("old snapshot remains at the active path"),
            original_snapshot,
        );
        {
            let store = state.traffic_store.lock().await;
            assert_eq!(store.list_records().len(), 1);
            assert_eq!(store.proxy_instance(id), Some(instance));
            assert_eq!(store.generation(), generation_before);
            assert_eq!(store.publication_epoch().capture(), epoch_before);
        }
        let reopened_before_retry = TrafficStore::new_in(dir.path(), true, false);
        assert_eq!(reopened_before_retry.list_records().len(), 1);
        assert!(reopened_before_retry.get_by_id(id).is_some());
        drop(reopened_before_retry);

        // The instance-scoped injected fault has now been consumed; this is
        // an explicit retry through the same command entry point.
        assert_eq!(clear_traffic(&state).await, Ok(()));
        drop(state);
        let reopened_after_retry = TrafficStore::new_in(dir.path(), true, false);
        assert!(reopened_after_retry.list_records().is_empty());
        assert!(reopened_after_retry.get_by_id(id).is_none());
    }

    #[tokio::test]
    async fn clear_restart_spill_delete_failure_preserves_state_and_retries() {
        let dir = tempfile::tempdir().expect("test-only store directory");
        let state = clear_test_state(dir.path(), false, true);
        let id = "clear-spill-old-synthetic";
        let instance = proxy::TrafficStorage::new_record_instance().expect("synthetic identity");
        let (generation_before, epoch_before) = {
            let mut store = state.traffic_store.lock().await;
            let epoch = store.publication_epoch();
            store.add_publication(TrafficPublication::tracked(
                record(id, "/spill-fixture"),
                Some(instance),
                &epoch,
            ));
            for index in 1..=5_000 {
                store.add_traffic_record(record(
                    &format!("clear-spill-fill-{index}"),
                    "/spill-fixture",
                ));
            }
            assert!(store.get_by_id(id).is_some(), "known record spilled to SQL");
            store.set_full_persistence(true);
            store.persist();
            (store.generation(), epoch.capture())
        };
        state.settings.lock().await.full_persistence = true;
        let db = rusqlite::Connection::open(dir.path().join("body_spill.db"))
            .expect("open synthetic spill database");
        db.execute_batch(
            "CREATE TRIGGER reject_synthetic_clear BEFORE DELETE ON spilled_records
             BEGIN SELECT RAISE(ABORT, 'synthetic clear fault'); END;",
        )
        .expect("install reversible test-only SQL fault");
        drop(db);
        let snapshot_before_clear =
            std::fs::read(dir.path().join(crate::model::traffic::SESSION_STORE_FILE))
                .expect("read persisted snapshot before spill clear");

        let command_result = clear_traffic(&state).await;
        let memory_rows_after_command = state.traffic_store.lock().await.list_records();
        let clear_error = command_result.expect_err("spill failure reaches the command caller");
        assert!(clear_error.contains(
            "the previous session snapshot was restored and current sessions remain available: synthetic clear fault"
        ));
        assert_eq!(memory_rows_after_command.len(), 5_001);
        {
            let store = state.traffic_store.lock().await;
            assert!(store.get_by_id(id).is_some());
            assert_eq!(store.proxy_instance(id), Some(instance));
            assert_eq!(store.generation(), generation_before);
            assert_eq!(store.publication_epoch().capture(), epoch_before);
        }
        let restored_snapshot =
            std::fs::read(dir.path().join(crate::model::traffic::SESSION_STORE_FILE))
                .expect("read restored snapshot after spill delete failure");
        assert_eq!(restored_snapshot, snapshot_before_clear);
        let reopened_after_failure = TrafficStore::new_in(dir.path(), true, true);
        assert_eq!(reopened_after_failure.list_records().len(), 5_000);
        assert!(reopened_after_failure.get_by_id(id).is_some());
        drop(reopened_after_failure);

        let db = rusqlite::Connection::open(dir.path().join("body_spill.db"))
            .expect("open synthetic spill database to resolve the fault");
        db.execute_batch("DROP TRIGGER reject_synthetic_clear;")
            .expect("remove the test-only SQL fault");
        drop(db);

        assert_eq!(clear_traffic(&state).await, Ok(()));
        {
            let store = state.traffic_store.lock().await;
            assert!(store.is_empty());
            assert!(store.generation() != generation_before);
            assert_eq!(store.proxy_instance(id), None);
        }
        drop(state);
        let reopened_after_retry = TrafficStore::new_in(dir.path(), false, true);
        assert!(reopened_after_retry.list_records().is_empty());
        assert!(reopened_after_retry.get_by_id(id).is_none());
        let db = rusqlite::Connection::open(dir.path().join("body_spill.db"))
            .expect("reopen synthetic spill database after retry");
        let rows: i64 = db
            .query_row("SELECT COUNT(*) FROM spilled_records", [], |row| row.get(0))
            .expect("count cleared synthetic spill rows");
        assert_eq!(rows, 0);
    }

    #[tokio::test]
    async fn delayed_annotation_after_clear_and_same_id_reinsert_is_rejected() {
        let dir = tempfile::tempdir().expect("test-only store directory");
        let store = tokio::sync::Mutex::new(TrafficStore::new_in(dir.path(), false, false));
        let id = "synthetic-shared-id";
        let instance_a = proxy::TrafficStorage::new_record_instance().expect("A identity");
        let instance_b = proxy::TrafficStorage::new_record_instance().expect("B identity");
        let epoch = store.lock().await.publication_epoch();
        {
            let mut guard = store.lock().await;
            guard.add_publication(TrafficPublication::tracked(
                record(id, "/A"),
                Some(instance_a),
                &epoch,
            ));
        }
        let old_generation = store.lock().await.generation();
        {
            let mut guard = store.lock().await;
            guard.clear().expect("clear before reinsert");
            let mut next = record(id, "/B");
            if let StoreRecord::Proxy(proxy_record) = &mut next {
                proxy_record.metadata.tags = vec!["B tag".into()];
                proxy_record.metadata.notes = Some("B note".into());
            }
            guard.add_publication(TrafficPublication::tracked(next, Some(instance_b), &epoch));
        }

        assert!(
            save_notes_for_identity(
                &store,
                None,
                old_generation,
                id,
                "late A".into(),
                Some(instance_a)
            )
            .await
            .is_err()
        );
        let current_generation = {
            let mut guard = store.lock().await;
            assert!(
                guard
                    .update_tags_for_identity(
                        old_generation,
                        id,
                        Some(instance_a),
                        vec!["late A tag".into()]
                    )
                    .is_err()
            );
            let current = guard.get_by_id(id).expect("B exists");
            let current = current.as_proxy().expect("proxy B");
            assert_eq!(current.metadata.tags, vec!["B tag"]);
            assert_eq!(current.metadata.notes.as_deref(), Some("B note"));
            guard.generation()
        };
        assert!(
            save_notes_for_identity(
                &store,
                None,
                current_generation,
                id,
                "B updated".into(),
                Some(instance_b)
            )
            .await
            .is_ok()
        );
        let current = store.lock().await.get_by_id(id).expect("B still exists");
        assert_eq!(
            current
                .as_proxy()
                .and_then(|record| record.metadata.notes.as_deref()),
            Some("B updated")
        );
    }

    #[tokio::test]
    async fn same_id_old_storage_handle_rolls_back_and_current_database_saves() {
        let storage_a = proxy::TrafficStorage::memory_for_tests(8).await;
        let storage_b = proxy::TrafficStorage::memory_for_tests(8).await;
        let id = "same-id-two-memory-databases";
        let instance_a = proxy::TrafficStorage::new_record_instance().expect("A identity");
        let instance_b = proxy::TrafficStorage::new_record_instance().expect("B identity");
        let make_proxy = |path: &str| match record(id, path) {
            StoreRecord::Proxy(record) => *record,
            _ => unreachable!("test helper creates proxy records"),
        };
        let proxy_a = make_proxy("/database-A");
        let proxy_b = make_proxy("/database-B");
        for (storage, record, instance) in [
            (&storage_a, &proxy_a, instance_a),
            (&storage_b, &proxy_b, instance_b),
        ] {
            assert!(
                storage
                    .reserve_record_instance(id, instance)
                    .await
                    .expect("reserve")
            );
            storage
                .save_with_instance(record, instance)
                .await
                .expect("initial save");
        }
        storage_a
            .update_notes_for_instance(id, instance_a, Some("A durable"))
            .await
            .expect("seed A");
        storage_b
            .update_notes_for_instance(id, instance_b, Some("B durable"))
            .await
            .expect("seed B");

        let store =
            tokio::sync::Mutex::new(TrafficStore::new_in(std::path::Path::new(""), false, false));
        let mut store_record_b = record(id, "/database-B");
        if let StoreRecord::Proxy(record) = &mut store_record_b {
            record.metadata.notes = Some("B durable".into());
        }
        let generation = {
            let mut store = store.lock().await;
            let epoch = store.publication_epoch();
            store.add_publication(TrafficPublication::tracked(
                store_record_b,
                Some(instance_b),
                &epoch,
            ));
            store.generation()
        };
        let stale_result = save_annotations_for_identity(
            &store,
            Some(&storage_a),
            generation,
            id,
            Some(vec!["A late tag".into()]),
            Some("late A overwrite".into()),
            Some(instance_a),
        )
        .await;
        assert!(
            stale_result.is_err(),
            "old service storage handle must fail current Store identity validation"
        );
        assert_eq!(
            storage_a
                .get(id)
                .await
                .expect("read A")
                .unwrap()
                .metadata
                .notes
                .as_deref(),
            Some("A durable")
        );
        assert_eq!(
            storage_b
                .get(id)
                .await
                .expect("read B")
                .unwrap()
                .metadata
                .notes
                .as_deref(),
            Some("B durable")
        );
        assert_eq!(
            store
                .lock()
                .await
                .get_by_id(id)
                .unwrap()
                .as_proxy()
                .unwrap()
                .metadata
                .notes
                .as_deref(),
            Some("B durable")
        );

        save_annotations_for_identity(
            &store,
            Some(&storage_b),
            generation,
            id,
            Some(vec!["B committed tag".into()]),
            Some("B committed".into()),
            Some(instance_b),
        )
        .await
        .expect("B save");
        let after_a = storage_a.get(id).await.expect("read A after B").unwrap();
        let after_b = storage_b.get(id).await.expect("read B after save").unwrap();
        assert_eq!(after_a.metadata.notes.as_deref(), Some("A durable"));
        assert!(after_a.metadata.tags.is_empty());
        assert_eq!(after_b.metadata.notes.as_deref(), Some("B committed"));
        assert_eq!(after_b.metadata.tags, vec!["B committed tag".to_owned()]);
        let current = store.lock().await.get_by_id(id).unwrap();
        let current = current.as_proxy().unwrap();
        assert_eq!(current.metadata.notes.as_deref(), Some("B committed"));
        assert_eq!(current.metadata.tags, vec!["B committed tag".to_owned()]);
    }

    #[tokio::test]
    async fn unsubmitted_and_failed_annotation_commit_keep_sql_then_same_token_retry_succeeds() {
        let storage = proxy::TrafficStorage::memory_for_tests(8).await;
        let id = "unsubmitted-and-retry";
        let instance = proxy::TrafficStorage::new_record_instance().expect("identity");
        let proxy_record = match record(id, "/retry") {
            StoreRecord::Proxy(record) => *record,
            _ => unreachable!(),
        };
        assert!(
            storage
                .reserve_record_instance(id, instance)
                .await
                .expect("reserve")
        );
        storage
            .save_with_instance(&proxy_record, instance)
            .await
            .expect("initial save");
        storage
            .update_notes_for_instance(id, instance, Some("stored baseline"))
            .await
            .expect("seed note");
        let store =
            tokio::sync::Mutex::new(TrafficStore::new_in(std::path::Path::new(""), false, false));
        let generation = {
            let mut store = store.lock().await;
            let epoch = store.publication_epoch();
            store.add_publication(TrafficPublication::tracked(
                record(id, "/retry"),
                Some(instance),
                &epoch,
            ));
            store.generation()
        };

        // Editing without invoking a Save command has no persistence side effect.
        let unsubmitted = "typed but not submitted";
        assert_eq!(
            storage
                .get(id)
                .await
                .expect("read before submit")
                .unwrap()
                .metadata
                .notes
                .as_deref(),
            Some("stored baseline")
        );
        assert_eq!(
            store
                .lock()
                .await
                .get_by_id(id)
                .unwrap()
                .as_proxy()
                .unwrap()
                .metadata
                .notes
                .as_deref(),
            None
        );
        assert_eq!(unsubmitted, "typed but not submitted");

        let failed = save_annotations_for_identity(
            &store,
            Some(&storage),
            generation.wrapping_add(1),
            id,
            Some(vec!["failed tag".into()]),
            Some("failed attempt".into()),
            Some(instance),
        )
        .await;
        assert!(
            failed.is_err(),
            "stale generation rejects in the synchronous commit callback"
        );
        let after_failure = storage
            .get(id)
            .await
            .expect("read after failed attempt")
            .unwrap();
        assert_eq!(
            after_failure.metadata.notes.as_deref(),
            Some("stored baseline")
        );
        assert!(after_failure.metadata.tags.is_empty());
        let current = store.lock().await.get_by_id(id).unwrap();
        let current = current.as_proxy().unwrap();
        assert_eq!(current.metadata.notes, None);
        assert!(current.metadata.tags.is_empty());

        save_annotations_for_identity(
            &store,
            Some(&storage),
            generation,
            id,
            Some(vec!["retry tag".into()]),
            Some("retry accepted".into()),
            Some(instance),
        )
        .await
        .expect("same token retry");
        let after_retry = storage.get(id).await.expect("read after retry").unwrap();
        assert_eq!(
            after_retry.metadata.notes.as_deref(),
            Some("retry accepted")
        );
        assert_eq!(after_retry.metadata.tags, vec!["retry tag".to_owned()]);
        let current = store.lock().await.get_by_id(id).unwrap();
        let current = current.as_proxy().unwrap();
        assert_eq!(current.metadata.notes.as_deref(), Some("retry accepted"));
        assert_eq!(current.metadata.tags, vec!["retry tag".to_owned()]);
    }

    #[tokio::test]
    async fn command_commit_failure_rolls_back_sql_store_and_snapshot_then_same_token_retry_persists()
     {
        let dir = tempfile::tempdir().expect("test-only snapshot directory");
        let storage = proxy::TrafficStorage::memory_for_tests(8).await;
        let id = "command-commit-failure";
        let instance = proxy::TrafficStorage::new_record_instance().expect("identity");
        let mut initial = match record(id, "/command-commit") {
            StoreRecord::Proxy(record) => *record,
            _ => unreachable!(),
        };
        initial.metadata.tags = vec!["before tag".into()];
        initial.metadata.notes = Some("before note".into());
        assert!(
            storage
                .reserve_record_instance(id, instance)
                .await
                .expect("reserve")
        );
        storage
            .save_with_instance(&initial, instance)
            .await
            .expect("initial SQL row");

        let mut traffic = TrafficStore::new_in(dir.path(), true, false);
        let epoch = traffic.publication_epoch();
        traffic.add_publication(TrafficPublication::tracked(
            StoreRecord::Proxy(Box::new(initial)),
            Some(instance),
            &epoch,
        ));
        let generation = traffic.generation();
        let store = tokio::sync::Mutex::new(traffic);
        let snapshot_path = dir.path().join(crate::model::traffic::SESSION_STORE_FILE);
        let before_snapshot = std::fs::read_to_string(&snapshot_path).expect("initial snapshot");

        storage
            .install_deferred_annotation_commit_failure_for_tests()
            .await
            .expect("install deferred COMMIT failure");
        let failed = save_annotations_for_identity(
            &store,
            Some(&storage),
            generation,
            id,
            Some(vec!["after tag".into()]),
            Some("after note".into()),
            Some(instance),
        )
        .await;
        assert!(
            failed
                .as_ref()
                .is_err_and(|error| error.contains("FOREIGN KEY")),
            "expected deferred COMMIT failure, got {failed:?}"
        );
        let sql_after_failure = storage
            .get(id)
            .await
            .expect("read SQL after rollback")
            .expect("row remains");
        assert_eq!(sql_after_failure.metadata.tags, vec!["before tag"]);
        assert_eq!(
            sql_after_failure.metadata.notes.as_deref(),
            Some("before note")
        );
        let memory_after_failure = store.lock().await.get_by_id(id).expect("Store row remains");
        let memory_after_failure = memory_after_failure.as_proxy().expect("proxy row");
        assert_eq!(memory_after_failure.metadata.tags, vec!["before tag"]);
        assert_eq!(
            memory_after_failure.metadata.notes.as_deref(),
            Some("before note")
        );
        assert_eq!(
            std::fs::read_to_string(&snapshot_path).expect("snapshot after rollback"),
            before_snapshot
        );

        storage
            .remove_deferred_annotation_commit_failure_for_tests()
            .await
            .expect("remove deferred COMMIT failure");
        let locked_store = store.lock().await;
        let busy = save_annotations_for_identity(
            &store,
            Some(&storage),
            generation,
            id,
            Some(vec!["busy tag".into()]),
            Some("busy note".into()),
            Some(instance),
        )
        .await;
        assert!(busy.as_ref().is_err_and(|error| error.contains("busy")));
        let sql_after_busy = storage
            .get(id)
            .await
            .expect("read SQL after Store lock busy")
            .expect("row remains");
        assert_eq!(sql_after_busy.metadata.tags, vec!["before tag"]);
        assert_eq!(
            sql_after_busy.metadata.notes.as_deref(),
            Some("before note")
        );
        assert_eq!(
            locked_store
                .get_by_id(id)
                .unwrap()
                .as_proxy()
                .unwrap()
                .metadata
                .notes
                .as_deref(),
            Some("before note")
        );
        assert_eq!(
            std::fs::read_to_string(&snapshot_path).expect("snapshot after lock busy"),
            before_snapshot
        );
        drop(locked_store);
        save_annotations_for_identity(
            &store,
            Some(&storage),
            generation,
            id,
            Some(vec!["retry tag".into()]),
            Some("retry note".into()),
            Some(instance),
        )
        .await
        .expect("same-token command retry");
        let sql_after_retry = storage
            .get(id)
            .await
            .expect("read SQL after retry")
            .expect("row remains");
        assert_eq!(sql_after_retry.metadata.tags, vec!["retry tag"]);
        assert_eq!(
            sql_after_retry.metadata.notes.as_deref(),
            Some("retry note")
        );
        let memory_after_retry = store
            .lock()
            .await
            .get_by_id(id)
            .expect("Store row after retry");
        let memory_after_retry = memory_after_retry.as_proxy().expect("proxy row");
        assert_eq!(memory_after_retry.metadata.tags, vec!["retry tag"]);
        assert_eq!(
            memory_after_retry.metadata.notes.as_deref(),
            Some("retry note")
        );
        let snapshot_after_retry =
            std::fs::read_to_string(&snapshot_path).expect("snapshot after retry");
        assert!(snapshot_after_retry.contains("retry note"));
        assert!(snapshot_after_retry.contains("retry tag"));
        assert!(!snapshot_after_retry.contains("after note"));
    }

    #[tokio::test]
    async fn cancellation_after_commit_leaves_snapshot_stale_without_rolling_back_sql_or_store() {
        let dir = tempfile::tempdir().expect("test-only snapshot directory");
        let storage = std::sync::Arc::new(proxy::TrafficStorage::memory_for_tests(8).await);
        let id = "command-post-commit-cancel";
        let instance = proxy::TrafficStorage::new_record_instance().expect("identity");
        let mut initial = match record(id, "/cancel") {
            StoreRecord::Proxy(record) => *record,
            _ => unreachable!(),
        };
        initial.metadata.notes = Some("before note".into());
        assert!(
            storage
                .reserve_record_instance(id, instance)
                .await
                .expect("reserve")
        );
        storage
            .save_with_instance(&initial, instance)
            .await
            .expect("initial SQL row");
        let mut traffic = TrafficStore::new_in(dir.path(), true, false);
        let epoch = traffic.publication_epoch();
        traffic.add_publication(TrafficPublication::tracked(
            StoreRecord::Proxy(Box::new(initial)),
            Some(instance),
            &epoch,
        ));
        let generation = traffic.generation();
        let store = std::sync::Arc::new(tokio::sync::Mutex::new(traffic));
        let snapshot_path = dir.path().join(crate::model::traffic::SESSION_STORE_FILE);
        let before_snapshot = std::fs::read_to_string(&snapshot_path).expect("initial snapshot");
        let (committed_tx, committed_rx) = tokio::sync::oneshot::channel();
        let task_store = std::sync::Arc::clone(&store);
        let task_storage = std::sync::Arc::clone(&storage);
        let task = tokio::spawn(async move {
            save_annotations_for_identity_after_commit(
                &task_store,
                Some(&task_storage),
                generation,
                id,
                Some(vec!["committed tag".into()]),
                Some("committed note".into()),
                Some(instance),
                || async move {
                    let _ = committed_tx.send(());
                    std::future::pending::<()>().await;
                },
            )
            .await
        });
        committed_rx
            .await
            .expect("commit reached post-commit suspension");
        let sql = storage
            .get(id)
            .await
            .expect("read committed SQL")
            .expect("row remains");
        assert_eq!(sql.metadata.notes.as_deref(), Some("committed note"));
        let in_memory = store
            .lock()
            .await
            .get_by_id(id)
            .expect("Store row committed");
        assert_eq!(
            in_memory.as_proxy().unwrap().metadata.notes.as_deref(),
            Some("committed note")
        );
        task.abort();
        assert!(task.await.expect_err("task was cancelled").is_cancelled());
        assert_eq!(
            std::fs::read_to_string(snapshot_path).expect("snapshot after cancellation"),
            before_snapshot,
            "cancellation may leave the documented best-effort snapshot stale, but must not undo committed SQL/Store values"
        );
    }

    #[tokio::test]
    async fn clear_after_commit_before_snapshot_reacquire_does_not_restore_old_record() {
        let dir = tempfile::tempdir().expect("test-only snapshot directory");
        let storage = proxy::TrafficStorage::memory_for_tests(8).await;
        let id = "command-post-commit-clear";
        let instance = proxy::TrafficStorage::new_record_instance().expect("identity");
        let mut initial = match record(id, "/clear") {
            StoreRecord::Proxy(record) => *record,
            _ => unreachable!(),
        };
        initial.metadata.notes = Some("before note".into());
        assert!(
            storage
                .reserve_record_instance(id, instance)
                .await
                .expect("reserve")
        );
        storage
            .save_with_instance(&initial, instance)
            .await
            .expect("initial SQL row");
        let mut traffic = TrafficStore::new_in(dir.path(), true, false);
        let epoch = traffic.publication_epoch();
        traffic.add_publication(TrafficPublication::tracked(
            StoreRecord::Proxy(Box::new(initial)),
            Some(instance),
            &epoch,
        ));
        let generation = traffic.generation();
        let store = tokio::sync::Mutex::new(traffic);
        let snapshot_path = dir.path().join(crate::model::traffic::SESSION_STORE_FILE);
        let before_snapshot = std::fs::read_to_string(&snapshot_path).expect("initial snapshot");
        assert!(before_snapshot.contains(id));
        let clear_storage = &storage;
        let clear_store = &store;
        save_annotations_for_identity_after_commit(
            &store,
            Some(&storage),
            generation,
            id,
            Some(vec!["committed tag".into()]),
            Some("committed note".into()),
            Some(instance),
            || async move {
                clear_storage
                    .clear_dataset(|| async { clear_store.lock().await.clear() })
                    .await
                    .expect("clear current dataset after annotation commit");
            },
        )
        .await
        .expect("save then clear");
        assert!(store.lock().await.get_by_id(id).is_none());
        let after_clear = std::fs::read_to_string(snapshot_path).expect("snapshot after clear");
        assert!(
            !after_clear.contains(id),
            "post-commit persist must observe the cleared current Store"
        );
        assert!(
            storage
                .get(id)
                .await
                .expect("SQL row remains available for engine history")
                .is_some()
        );
    }

    #[tokio::test]
    async fn same_instance_terminal_stale_note_does_not_restore_explicit_clear() {
        let dir = tempfile::tempdir().expect("test-only store directory");
        let store = tokio::sync::Mutex::new(TrafficStore::new_in(dir.path(), false, false));
        let epoch = store.lock().await.publication_epoch();
        let id = "terminal-session-record";
        let instance = proxy::TrafficStorage::new_record_instance().expect("identity");
        let generation = {
            let mut guard = store.lock().await;
            guard.add_publication(TrafficPublication::tracked(
                record(id, "/same"),
                Some(instance),
                &epoch,
            ));
            guard.generation()
        };
        save_notes_for_identity(
            &store,
            None,
            generation,
            id,
            "saved UI note".into(),
            Some(instance),
        )
        .await
        .expect("save note");
        save_notes_for_identity(&store, None, generation, id, String::new(), Some(instance))
            .await
            .expect("explicit clear");

        let mut stale_terminal = record(id, "/same");
        if let StoreRecord::Proxy(proxy_record) = &mut stale_terminal {
            proxy_record.metadata.notes = Some("stale stream note".into());
        }
        store
            .lock()
            .await
            .add_publication(TrafficPublication::tracked(
                stale_terminal,
                Some(instance),
                &epoch,
            ));
        let visible = store.lock().await.get_by_id(id).expect("record remains");
        assert_eq!(
            visible.as_proxy().and_then(|r| r.metadata.notes.as_deref()),
            None
        );
    }
}

#[cfg(all(test, feature = "test-support"))]
mod clear_order_worker_tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::Ordering;

    fn proxy_record(id: &str, path: &str) -> proxy::TrafficRecord {
        let request = proxy::RequestRecord {
            method: "GET".into(),
            uri: format!("https://clear-order.test{path}"),
            scheme: Some("https".into()),
            host: Some("clear-order.test".into()),
            path: path.into(),
            query: None,
            headers: HashMap::new(),
            body: None,
            content_type: None,
            content_length: None,
        };
        let mut record = proxy::TrafficRecord::new(
            request,
            "127.0.0.1:12001".parse().expect("client address"),
            "127.0.0.1:443".parse().expect("server address"),
        );
        record.id = id.to_owned();
        record
    }

    #[tokio::test]
    async fn real_storage_worker_finishes_before_none_clear_and_accepts_new_generation() {
        let owner = crate::Backend::for_ui_tests();
        let storage = std::sync::Arc::new(proxy::TrafficStorage::memory_for_tests(8).await);
        let epoch = owner
            .state
            .traffic_store
            .lock()
            .await
            .publication_epoch()
            .shared_counter();
        assert!(owner.state.service.lock().await.proxy_storage().is_none());

        let old = proxy_record("clear-order-old", "/old");
        let old_id = old.id.clone();
        let (input_tx, input_rx) = tokio::sync::mpsc::unbounded_channel();
        let (mut stored_rx, worker) =
            proxy::spawn_storage_receiver_for_tests(input_rx, storage.clone(), epoch.clone());
        let old_generation = epoch.load(Ordering::Acquire);
        proxy::TrafficRecordSender::new(input_tx.clone(), epoch.clone())
            .capture()
            .send(old)
            .expect("send synthetic record through stamped worker input queue");
        let old_stored = tokio::time::timeout(std::time::Duration::from_secs(5), stored_rx.recv())
            .await
            .expect("old worker output timeout")
            .expect("old worker output");
        assert_eq!(old_stored.record.id, old_id);
        assert_eq!(old_stored.dataset_generation, old_generation);
        assert!(old_stored.instance.is_some());
        let old_write = storage
            .get(&old_id)
            .await
            .expect("read completed old SQL write");
        assert!(
            old_write.is_some(),
            "worker output follows completed SQL write"
        );
        drop(input_tx);
        tokio::time::timeout(std::time::Duration::from_secs(5), worker)
            .await
            .expect("old worker exit timeout")
            .expect("old worker exited normally");

        clear_traffic(&owner.state)
            .await
            .expect("actual None-storage clear command");
        let new_generation = epoch.load(Ordering::Acquire);
        assert_ne!(new_generation, old_generation);
        assert!(
            storage
                .get(&old_id)
                .await
                .expect("read preserved SQL history")
                .is_some(),
            "None clear keeps already completed SQL history"
        );
        {
            let store = owner.state.traffic_store.lock().await;
            assert!(store.hot_records().is_empty());
            assert!(!store.contains_proxy(&old_id));
        }

        let new = proxy_record("clear-order-new", "/new");
        let new_id = new.id.clone();
        let (new_tx, new_rx) = tokio::sync::mpsc::unbounded_channel();
        let (mut new_stored_rx, new_worker) =
            proxy::spawn_storage_receiver_for_tests(new_rx, storage.clone(), epoch.clone());
        proxy::TrafficRecordSender::new(new_tx.clone(), epoch.clone())
            .capture()
            .send(new)
            .expect("send new record through stamped worker input queue");
        let new_stored =
            tokio::time::timeout(std::time::Duration::from_secs(5), new_stored_rx.recv())
                .await
                .expect("new worker output timeout")
                .expect("new worker output");
        assert_eq!(new_stored.record.id, new_id);
        assert_eq!(new_stored.dataset_generation, new_generation);
        assert!(new_stored.instance.is_some());
        assert!(
            storage
                .get(&new_id)
                .await
                .expect("read new SQL row")
                .is_some()
        );
        drop(new_tx);
        tokio::time::timeout(std::time::Duration::from_secs(5), new_worker)
            .await
            .expect("new worker exit timeout")
            .expect("new worker exited normally");
    }
}
