use crate::config::{ACCESS_LOG_FILE, SYSTEM_LOG_FILE};
use std::str::FromStr;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::{filter::filter_fn, fmt, prelude::*};

#[allow(unused)]
pub use tracing::{debug, error, info, warn};

/// Initialize the logger with the RUST_LOG environment variable.
pub fn init_logger(log_dir_path: Option<&str>) {
    let level = std::env::var("RUST_LOG")
        .ok()
        .and_then(|s| tracing::Level::from_str(&s).ok())
        .unwrap_or(tracing::Level::TRACE);

    match log_dir_path {
        None => init_stdio_logger(level),
        Some(path) => init_file_logger(level, path),
    }
}

/// file logging
fn init_file_logger(level: tracing::Level, log_dir_path: &str) {
    let filter = LevelFilter::from_level(level);
    let log_dir = std::path::Path::new(log_dir_path);

    if !log_dir.exists() {
        if let Err(err) = std::fs::create_dir_all(log_dir) {
            eprintln!(
                "Failed to create log directory {}: {}, falling back to stdio",
                log_dir.display(),
                err
            );
            init_stdio_logger(level);
            return;
        }
    }

    let _access_log_path = log_dir.join(ACCESS_LOG_FILE);
    let system_log_path = log_dir.join(SYSTEM_LOG_FILE);

    let system_log = match open_log_file(&system_log_path) {
        Ok(file) => file,
        Err(err) => {
            eprintln!(
                "Failed to open system log file {}: {}, falling back to stdio",
                system_log_path.display(),
                err
            );
            init_stdio_logger(level);
            return;
        }
    };

    let system_layer = fmt::layer()
        .with_file(true)
        .with_line_number(true)
        .with_thread_ids(false)
        .with_thread_names(false)
        .with_target(false)
        .with_level(true)
        .compact()
        .with_ansi(false)
        .with_writer(system_log)
        .with_filter(filter);

    tracing_subscriber::registry().with(system_layer).init();
}

/// stdio logging
fn init_stdio_logger(level: tracing::Level) {
    let base_layer = fmt::layer().with_level(true).with_thread_ids(false);

    let debug = level > tracing::Level::INFO;
    let filter = filter_fn(move |metadata| {
        if debug {
            (is_cargo_pkg(metadata) && metadata.level() <= &level)
                || metadata.level() <= &tracing::Level::INFO.min(level)
        } else {
            (is_cargo_pkg(metadata) && metadata.level() <= &level)
                || metadata.level() <= &tracing::Level::WARN.min(level)
        }
    });

    let stdio_layer = if debug {
        base_layer
            .with_line_number(true)
            .with_target(true)
            .with_thread_names(true)
            .with_target(true)
            .compact()
            .with_filter(filter)
    } else {
        base_layer.with_target(false).compact().with_filter(filter)
    };

    tracing_subscriber::registry().with(stdio_layer).init();
}

/// Access log filter
struct AccessLogFilter;
impl<S> tracing_subscriber::layer::Filter<S> for AccessLogFilter {
    fn enabled(
        &self,
        metadata: &tracing::Metadata<'_>,
        _: &tracing_subscriber::layer::Context<'_, S>,
    ) -> bool {
        is_cargo_pkg(metadata) && metadata.level() >= &tracing::Level::INFO
    }
}

#[inline]
fn open_log_file<P>(path: P) -> Result<std::fs::File, std::io::Error>
where
    P: AsRef<std::path::Path>,
{
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
}

#[inline]
fn is_cargo_pkg(metadata: &tracing::Metadata<'_>) -> bool {
    let pkg_name = env!("CARGO_PKG_NAME").replace('-', "_");
    metadata.target().starts_with(&pkg_name)
}
