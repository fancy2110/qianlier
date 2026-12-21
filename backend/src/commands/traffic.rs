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

/// Export the current proxy traffic records as a HAR 1.2 document.
///
/// `ids` optionally restricts the export to a specific set of record ids; when
/// empty, every proxy record in the store is exported. Capture/VPN records are
/// skipped because HAR only models HTTP transactions.
pub async fn export_traffic_har(
    state: &AppState,
    ids: Option<Vec<String>>,
) -> Result<String, String> {
    let store = state.traffic_store.lock().await;
    let hot_matched: Vec<&proxy::TrafficRecord> = store
        .hot_records()
        .iter()
        .filter_map(|record| {
            let proxy_record = record.as_proxy()?;
            match &ids {
                Some(wanted) if !wanted.contains(&proxy_record.id) => None,
                _ => Some(proxy_record),
            }
        })
        .collect();

    // A full export only serializes the resident hot window so a long history
    // is never read entirely off disk into memory. An explicit selection may
    // include cold records, which are paged back one row at a time.
    match &ids {
        Some(wanted) => {
            let hot_ids: std::collections::HashSet<&str> = hot_matched
                .iter()
                .map(|record| record.id.as_str())
                .collect();
            let mut paged: Vec<proxy::TrafficRecord> = Vec::new();
            for id in wanted {
                if hot_ids.contains(id.as_str()) {
                    continue;
                }
                if let Some(record) = store.get_by_id(id) {
                    if let Some(proxy_record) = record.as_proxy() {
                        paged.push(proxy_record.clone());
                    }
                }
            }
            let paged_refs: Vec<&proxy::TrafficRecord> = paged.iter().collect();
            let combined: Vec<&proxy::TrafficRecord> =
                hot_matched.into_iter().chain(paged_refs).collect();
            proxy::har::export_har(&combined).map_err(|error| {
                warn!(target: "qianlier_ipc", command = "export_traffic_har", selected = true, %error, "ipc.command.failed");
                error.to_string()
            })
        }
        None => proxy::har::export_har(&hot_matched).map_err(|error| {
            warn!(target: "qianlier_ipc", command = "export_traffic_har", selected = false, %error, "ipc.command.failed");
            error.to_string()
        }),
    }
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
    let mut store = state.traffic_store.lock().await;
    for record in imported {
        store.add_traffic_record(crate::model::traffic::TrafficRecord::Proxy(Box::new(
            record,
        )));
    }
    tracing::info!(
        target: "qianlier_ipc",
        command = "import_traffic_har",
        count,
        "ipc.command.complete"
    );
    Ok(count)
}

pub async fn clear_traffic(state: &AppState) -> Result<(), String> {
    let mut store = state.traffic_store.lock().await;
    store.clear();
    Ok(())
}

pub async fn update_traffic_notes(
    state: &AppState,
    id: String,
    notes: String,
) -> Result<(), String> {
    let storage = state.service.lock().await.proxy_storage();
    if let Some(storage) = storage {
        storage
            .update_notes(&id, (!notes.is_empty()).then_some(notes.as_str()))
            .await
            .map_err(|error| {
                warn!(target: "qianlier_ipc", command = "update_traffic_notes", %id, %error, "ipc.command.failed");
                error.to_string()
            })?;
    }
    state
        .traffic_store
        .lock()
        .await
        .update_notes(&id, notes)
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
