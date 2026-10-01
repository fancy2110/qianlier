use tauri::{AppHandle, State};

use crate::startup_trace::StartupTimeline;

/// Webview-side startup stage payload.
///
/// * `stage`: short kebab-case name, logged as `startup.ui.<stage>`.
/// * `ui_elapsed_ms`: `performance.now()` when the stage occurred.
/// * `mark_wall_ms`: `Date.now()` at the stage.
/// * `invoke_wall_ms`: `Date.now()` immediately before the IPC call.
#[tauri::command]
pub fn startup_stage(
    app: AppHandle,
    timeline: State<'_, StartupTimeline>,
    stage: String,
    ui_elapsed_ms: f64,
    mark_wall_ms: f64,
    invoke_wall_ms: f64,
) {
    let _ = app;
    if stage.len() > 64 || !stage.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        tracing::warn!("Ignoring startup stage with invalid name: {stage}");
        return;
    }
    timeline.ui(&stage, ui_elapsed_ms, mark_wall_ms, invoke_wall_ms);
}

/// Aggregate per-method timing collected process-wide (backing the in-app
/// performance viewer). Returns methods slowest-first.
#[tauri::command]
pub fn get_perf_snapshot() -> Vec<crate::method_perf::MethodPerfStats> {
    crate::method_perf::snapshot()
}
