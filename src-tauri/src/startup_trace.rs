//! Process-wide startup timeline.
//!
//! [`StartupTimeline`] owns a monotonic clock anchored before the Tauri runtime
//! is built. Both native setup stages (`startup.backend.*`) and webview-side
//! stages relayed over IPC (`startup.ui.*`) are logged against the same
//! `process_start` origin, so a slow launch can be read as one timeline in the
//! terminal. Webview clocks (`performance.now()`) are aligned to the native
//! clock on the first UI stage using paired webview/native wall-clock readings.

use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tracing::info;

#[derive(Default)]
struct TimelineInner {
    process_start: Option<Instant>,
    /// Value to add to a webview `performance.now()` reading to map it onto
    /// the native elapsed-since-process-start axis.
    ui_clock_offset_ms: Option<f64>,
}

#[derive(Default, Clone)]
pub struct StartupTimeline {
    inner: Arc<Mutex<TimelineInner>>,
}

impl StartupTimeline {
    pub fn new() -> Self {
        Self::default()
    }

    /// Anchor the timeline. Call once, as early as possible in `run`.
    pub fn anchor(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .process_start = Some(Instant::now());
    }

    fn process_elapsed_ms(&self) -> f64 {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .process_start
            .map(|start| start.elapsed().as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }

    /// Log a native backend stage against the process anchor.
    pub fn backend(&self, stage: &str, step_ms: u128, total_ms: u128) {
        let since_process = self.process_elapsed_ms().round() as u128;
        info!(
            target: "qianlier_startup",
            stage,
            step_ms,
            total_ms,
            since_process_ms = since_process,
            "startup.backend.{stage} step_ms={step_ms} total_ms={total_ms} since_process_ms={since_process}"
        );
        eprintln!(
            "startup.backend.{stage} step_ms={step_ms} total_ms={total_ms} since_process_ms={since_process}"
        );
    }

    /// Log a native, non-backend milestone (e.g. webview load lifecycle).
    pub fn native(&self, stage: &str) {
        let since_process = self.process_elapsed_ms().round() as u128;
        info!(
            target: "qianlier_startup",
            stage,
            since_process_ms = since_process,
            "startup.native.{stage} since_process_ms={since_process}"
        );
        eprintln!("startup.native.{stage} since_process_ms={since_process}");
    }

    /// Record a webview-relayed stage.
    ///
    /// * `ui_elapsed_ms`: `performance.now()` when the stage occurred.
    /// * `mark_wall_ms`: `Date.now()` captured at (or as close as possible to)
    ///   the stage.
    /// * `invoke_wall_ms`: `Date.now()` captured immediately before the IPC
    ///   call; together with the native receive time it measures IPC latency.
    pub fn ui(&self, stage: &str, ui_elapsed_ms: f64, mark_wall_ms: f64, invoke_wall_ms: f64) {
        let native_receive_wall_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0);
        let ipc_latency_ms = (native_receive_wall_ms - invoke_wall_ms).max(0.0).round();

        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.ui_clock_offset_ms.is_none() {
            // Map "performance.now() elapsed" onto "native process elapsed":
            //   process_age(now) = elapsed_now
            //   process_age(mark) = elapsed_now - (receive_wall - mark_wall)
            //   offset = process_age(mark) - ui_elapsed(mark)
            let process_elapsed_now = guard
                .process_start
                .map(|start| start.elapsed().as_secs_f64() * 1000.0)
                .unwrap_or(0.0);
            let process_age_at_mark = process_elapsed_now - (native_receive_wall_ms - mark_wall_ms);
            guard.ui_clock_offset_ms = Some(process_age_at_mark - ui_elapsed_ms);
        }
        let offset = guard.ui_clock_offset_ms.unwrap_or(0.0);
        drop(guard);

        let since_process = (offset + ui_elapsed_ms).round().max(0.0) as u128;
        info!(
            target: "qianlier_startup",
            stage,
            ui_elapsed_ms = ui_elapsed_ms as u64,
            since_process_ms = since_process,
            ipc_latency_ms = ipc_latency_ms as u64,
            "startup.ui.{stage} ui_elapsed_ms={} since_process_ms={since_process} ipc_latency_ms={ipc_latency_ms}",
            ui_elapsed_ms as u64
        );
        eprintln!(
            "startup.ui.{stage} ui_elapsed_ms={} since_process_ms={since_process} ipc_latency_ms={ipc_latency_ms}",
            ui_elapsed_ms as u64
        );
    }
}
