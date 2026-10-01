//! Per-method execution timing.
//!
//! With tauri's `tracing` cargo feature, the `#[tauri::command]` macro emits
//! two spans per command:
//!
//! * `ipc::request::handler` — opened synchronously while the IPC message is
//!   dispatched; carries `cmd` and `kind`. For async commands it closes as soon
//!   as the future is spawned, so it does **not** reflect the method's runtime.
//! * `ipc::request::run` — for async commands it is `.instrument(...)`-attached
//!   to the spawned future and closes only when that future resolves; for
//!   blocking commands it wraps the body. It has no fields of its own.
//!
//! We stamp `run` and log the elapsed time when it closes. Command identity is
//! passed from `handler` to `run` through a per-thread stack rather than the
//! span hierarchy: in this runtime the entered handler span does not establish
//! itself as the contextual parent of `run`, but the two `on_new_span` calls do
//! happen synchronously, in order, on the dispatching thread.
//!
//! Both spans are DEBUG-level; the layer carries its own level-independent
//! filter so they are observed even while the console subscriber stays quiet.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use tracing::{Id, Subscriber, field::Field, span::Attributes};
use tracing_subscriber::{Layer, layer::Context, registry::LookupSpan};

const HANDLER_SPAN: &str = "ipc::request::handler";
const RUN_SPAN: &str = "ipc::request::run";

thread_local! {
    /// Stack of command identities opened on this thread; the innermost entry
    /// is the command whose `run` span is being created.
    static CURRENT: RefCell<Vec<CommandInfo>> = const { RefCell::new(Vec::new()) };
}

// ── Global aggregate collector (surfaced in the in-app perf viewer) ─────────

/// Aggregate timing for one command, accumulated process-wide.
#[derive(Debug, Clone, serde::Serialize)]
pub struct MethodPerfStats {
    pub name: String,
    pub count: u64,
    pub last_ms: f64,
    pub total_ms: f64,
    pub max_ms: f64,
}

static COLLECTOR: OnceLock<Mutex<HashMap<String, MethodPerfStats>>> = OnceLock::new();

fn collector() -> &'static Mutex<HashMap<String, MethodPerfStats>> {
    COLLECTOR.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Fold one completed call into the process-wide collector.
fn collect(name: &str, elapsed_ms: f64) {
    let mut map = collector()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    match map.get_mut(name) {
        Some(stats) => {
            stats.count += 1;
            stats.last_ms = elapsed_ms;
            stats.total_ms += elapsed_ms;
            if elapsed_ms > stats.max_ms {
                stats.max_ms = elapsed_ms;
            }
        }
        None => {
            map.insert(
                name.to_string(),
                MethodPerfStats {
                    name: name.to_string(),
                    count: 1,
                    last_ms: elapsed_ms,
                    total_ms: elapsed_ms,
                    max_ms: elapsed_ms,
                },
            );
        }
    }
}

/// Snapshot of backend aggregate stats, slowest method first.
pub fn snapshot() -> Vec<MethodPerfStats> {
    let map = collector()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    let mut values: Vec<_> = map.values().cloned().collect();
    values.sort_by(|a, b| {
        b.max_ms
            .partial_cmp(&a.max_ms)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    values
}

/// Command identity carried from the `handler` span to its `run` span.
#[derive(Clone)]
struct CommandInfo {
    cmd: String,
    kind: String,
}

/// Timing state attached to the `run` span.
struct RunTiming {
    start: Instant,
    cmd: String,
    kind: String,
}

#[derive(Default)]
pub struct MethodPerfLayer;

impl<S> Layer<S> for MethodPerfLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let name = attrs.metadata().name();
        let Some(span) = ctx.span(id) else {
            return;
        };

        if name == HANDLER_SPAN {
            let mut visitor = FieldVisitor::default();
            attrs.record(&mut visitor);
            CURRENT.with_borrow_mut(|stack| {
                // Drop any identity orphaned when a prior command produced no run
                // span (e.g. rejected during argument parsing).
                stack.clear();
                stack.push(CommandInfo {
                    cmd: visitor.cmd.unwrap_or_else(|| "?".to_string()),
                    kind: visitor.kind.unwrap_or_else(|| "?".to_string()),
                });
            });
        } else if name == RUN_SPAN {
            // The run span is materialized lazily (first future poll), right
            // after the handler span closed on this same thread; consume the
            // identity it left behind.
            let info = CURRENT.with_borrow_mut(|stack| stack.pop());
            span.extensions_mut().insert(RunTiming {
                start: Instant::now(),
                cmd: info
                    .as_ref()
                    .map(|c| c.cmd.clone())
                    .unwrap_or_else(|| "?".to_string()),
                kind: info
                    .as_ref()
                    .map(|c| c.kind.clone())
                    .unwrap_or_else(|| "?".to_string()),
            });
        }
    }

    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        let Some(span) = ctx.span(&id) else {
            return;
        };
        let name = span.metadata().name();

        // The handler identity deliberately stays resident for the next run span.
        if name != RUN_SPAN {
            return;
        }
        let extensions = span.extensions();
        let Some(timing) = extensions.get::<RunTiming>() else {
            return;
        };

        let elapsed = timing.start.elapsed();
        let elapsed_ms = elapsed.as_secs_f64() * 1000.0;
        collect(&timing.cmd, elapsed_ms);
        tracing::info!(
            target: "qianlier_perf",
            cmd = %timing.cmd,
            kind = %timing.kind,
            elapsed_ms = elapsed_ms,
            "perf.method"
        );
    }
}

#[derive(Default)]
struct FieldVisitor {
    cmd: Option<String>,
    kind: Option<String>,
}

impl tracing::field::Visit for FieldVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "cmd" => self.cmd = Some(value.to_string()),
            "kind" => self.kind = Some(value.to_string()),
            _ => {}
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        match field.name() {
            "cmd" => {
                // String values arrive quoted from `Debug`; strip the quotes.
                let raw = format!("{value:?}");
                self.cmd = Some(raw.trim_matches('"').to_string());
            }
            "kind" => self.kind = Some(format!("{value:?}")),
            _ => {}
        }
    }
}

/// Filter matching the spans the timing layer needs (handler + run).
pub fn is_perf_span(metadata: &tracing::Metadata<'_>) -> bool {
    matches!(metadata.name(), HANDLER_SPAN | RUN_SPAN)
}
