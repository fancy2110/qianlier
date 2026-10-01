//! Tracing initialization for the desktop runtime.
//!
//! Two layers run side by side with independent level filters:
//!  - console (stdout): `RUST_LOG`, defaulting to `info` for third-party
//!    targets and `debug` for the app's own `qianlier_*` targets;
//!  - daily rolling file: `QIANLIER_FILE_LOG`, defaulting to `debug` so
//!    postmortem debugging always has the core-flow detail.
//!
//! The file lives in the OS-conventional user log directory and old rotated
//! files are pruned after 14 days. A panic hook also routes every thread's
//! panics through `tracing` before falling back to the standard stderr output.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::SystemTime;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::Layer;
use tracing_subscriber::field::RecordFields;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::fmt::FormatFields;
use tracing_subscriber::fmt::format::{DefaultFields, Writer};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::{EnvFilter, util::SubscriberInitExt};

use crate::method_perf::MethodPerfLayer;

/// Field formatter used by the file layer only.
///
/// It behaves exactly like [`DefaultFields`], but its distinct type matters:
/// span extensions store formatted fields keyed by the formatter type, so a
/// layer pair sharing `DefaultFields` also shares one cached field string.
/// The console layer formats first and keeps ANSI escapes; without this
/// marker type the file layer would reuse that colored string and leak raw
/// escapes into the log file.
#[derive(Default)]
struct PlainFields(DefaultFields);

impl<'writer> FormatFields<'writer> for PlainFields {
    fn format_fields<R: RecordFields>(
        &self,
        writer: Writer<'writer>,
        fields: R,
    ) -> std::fmt::Result {
        self.0.format_fields(writer, fields)
    }
}

/// Prefix of the active and rotated log file names.
const LOG_FILE_PREFIX: &str = "qianlier.log";
/// Rotated files older than this (by modification time) are deleted at start.
const LOG_RETENTION_DAYS: u64 = 14;

/// Kept alive for the whole process so the non-blocking file writer thread
/// is not torn down when [`init`] returns.
static WORKER_GUARD: OnceLock<WorkerGuard> = OnceLock::new();

/// Resolve the OS-conventional per-user log directory.
#[cfg(target_os = "macos")]
fn log_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join("Library").join("Logs").join("qianlier"))
}

#[cfg(target_os = "windows")]
fn log_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|base| base.join("com.fancy2110.qianlier").join("logs"))
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn log_dir() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".local").join("state")))?;
    Some(state.join("qianlier").join("logs"))
}

/// Build an [`EnvFilter`] from `var`, falling back to `default`.
fn env_filter(var: &str, default: &'static str) -> EnvFilter {
    let parsed = std::env::var(var)
        .ok()
        .and_then(|directive| EnvFilter::try_new(directive).ok());
    parsed.unwrap_or_else(|| EnvFilter::new(default))
}

/// Delete rotated log files whose modification time is older than
/// [`LOG_RETENTION_DAYS`]. Run before the appender opens today's file.
fn prune_old_logs(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let cutoff = SystemTime::now().checked_sub(std::time::Duration::from_secs(
        LOG_RETENTION_DAYS * 24 * 60 * 60,
    ));
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(LOG_FILE_PREFIX) || name == LOG_FILE_PREFIX {
            continue;
        }
        let Some(cutoff) = cutoff else { continue };
        if entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .map(|modified| modified < cutoff)
            .unwrap_or(false)
        {
            match std::fs::remove_file(entry.path()) {
                Ok(()) => eprintln!("Pruned old log file: {}", entry.path().display()),
                Err(error) => eprintln!(
                    "Failed to prune old log file {}: {error}",
                    entry.path().display()
                ),
            }
        }
    }
}

/// Install a panic hook that records the panic (payload, source location and
/// backtrace) through tracing, then delegates to the previously installed
/// hook so the standard stderr behavior is preserved.
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<non-string panic payload>".to_string());
        let location = info
            .location()
            .map(|location| {
                format!(
                    "{}:{}:{}",
                    location.file(),
                    location.line(),
                    location.column()
                )
            })
            .unwrap_or_else(|| "<unknown>".to_string());
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        tracing::error!(
            target: "qianlier_runtime",
            %payload,
            %location,
            %backtrace,
            "runtime.panic"
        );
        default_hook(info);
    }));
}

pub(crate) fn init() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Console layer: env-filtered human logs, unchanged defaults.
    let console_filter = env_filter(
        "RUST_LOG",
        "info,qianlier=debug,qianlier_lib=debug,tunnel_gateway=debug,proxy=info",
    );
    let console_layer = tracing_subscriber::fmt::layer()
        .with_target(true)
        .with_level(true)
        .with_thread_names(true)
        .compact()
        .with_filter(console_filter);

    // File layer is optional: if the log directory cannot be created we keep
    // running with console output alone.
    let file_layer = match log_dir() {
        Some(dir) => {
            if let Err(error) = std::fs::create_dir_all(&dir) {
                eprintln!(
                    "Failed to create log directory {}: {error}; file logging disabled",
                    dir.display()
                );
                None
            } else {
                prune_old_logs(&dir);
                let appender = tracing_appender::rolling::daily(&dir, LOG_FILE_PREFIX);
                let (writer, guard) = tracing_appender::non_blocking(appender);
                // Ignore a duplicate guard (init called twice); the first one
                // already keeps the writer thread alive.
                let _ = WORKER_GUARD.set(guard);

                let file_filter = env_filter("QIANLIER_FILE_LOG", "debug");
                // PlainFields (not DefaultFields) keeps span fields out of the
                // shared ANSI field cache used by the console layer.
                let layer = tracing_subscriber::fmt::layer()
                    .with_writer(writer)
                    .fmt_fields(PlainFields::default())
                    .with_target(true)
                    .with_level(true)
                    .with_thread_names(true)
                    .compact()
                    .with_ansi(false)
                    .with_filter(file_filter);
                Some(layer)
            }
        }
        None => {
            eprintln!("Could not resolve a log directory; file logging disabled");
            None
        }
    };

    // Method timing: level-independent so command DEBUG spans are always timed.
    let perf_layer = MethodPerfLayer.with_filter(filter_fn(crate::method_perf::is_perf_span));

    tracing_subscriber::registry()
        .with(console_layer)
        .with(file_layer)
        .with(perf_layer)
        .try_init()?;

    install_panic_hook();
    Ok(())
}

/// Absolute path of the runtime log directory, for the "Open Logs" menu and
/// diagnostics. Returns `None` when the platform provides no home directory.
pub(crate) fn log_directory() -> Option<PathBuf> {
    log_dir()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    // set_var/remove_var are process-global; serialize filter tests.
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn env_filter_falls_back_when_unset_or_invalid() {
        let _guard = ENV_LOCK.lock().unwrap();
        let key = "QIANLIER_TEST_FILTER_FALLBACK";
        // SAFETY: tests holding ENV_LOCK are single-threaded for env access.
        unsafe { std::env::remove_var(key) };
        assert!(env_filter(key, "debug").to_string().contains("debug"));

        unsafe { std::env::set_var(key, "!!! not a filter !!!") };
        assert!(env_filter(key, "info").to_string().contains("info"));
        unsafe { std::env::remove_var(key) };
    }

    #[test]
    fn env_filter_uses_valid_env_directive() {
        let _guard = ENV_LOCK.lock().unwrap();
        let key = "QIANLIER_TEST_FILTER_SET";
        unsafe { std::env::set_var(key, "error") };
        assert!(env_filter(key, "debug").to_string().contains("error"));
        unsafe { std::env::remove_var(key) };
    }

    #[test]
    fn prune_keeps_active_recent_and_removes_expired() {
        let dir = tempfile::tempdir().expect("tempdir");
        let base = dir.path();
        std::fs::write(base.join(LOG_FILE_PREFIX), b"current").expect("write active");

        let old_path = base.join(format!("{LOG_FILE_PREFIX}.2000-01-01"));
        let old_file = std::fs::File::create(&old_path).expect("create old");
        old_file
            .set_modified(SystemTime::now() - Duration::from_secs(30 * 24 * 60 * 60))
            .expect("backdate old");
        drop(old_file);

        let recent_path = base.join(format!("{LOG_FILE_PREFIX}.2099-01-01"));
        let recent_file = std::fs::File::create(&recent_path).expect("create recent");
        recent_file
            .set_modified(SystemTime::now() - Duration::from_secs(60))
            .expect("backdate recent");
        drop(recent_file);

        prune_old_logs(base);

        assert!(!old_path.exists(), "expired rotated file is pruned");
        assert!(recent_path.exists(), "recent rotated file is kept");
        assert!(base.join(LOG_FILE_PREFIX).exists(), "active file is kept");
    }
}
