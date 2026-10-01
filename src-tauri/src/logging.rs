use tracing_subscriber::{Layer, filter::filter_fn, prelude::*};

use crate::method_perf::MethodPerfLayer;

pub(crate) fn init() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let filter = match tracing_subscriber::EnvFilter::try_from_default_env() {
        Ok(filter) => filter,
        Err(_) => tracing_subscriber::EnvFilter::new(
            "info,qianlier=debug,qianlier_lib=debug,tunnel_gateway=debug,proxy=info",
        ),
    };

    // Console output: normal env-filtered human logs.
    let fmt_layer = tracing_subscriber::fmt::layer()
        .with_target(true)
        .with_level(true)
        .with_thread_names(true)
        .compact()
        .with_filter(filter);

    // Method timing: level-independent so command DEBUG spans are always timed.
    let perf_layer = MethodPerfLayer.with_filter(filter_fn(|metadata| {
        crate::method_perf::is_perf_span(metadata)
    }));

    tracing_subscriber::registry()
        .with(fmt_layer)
        .with(perf_layer)
        .try_init()?;
    Ok(())
}
