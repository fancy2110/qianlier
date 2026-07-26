use tracing_subscriber::EnvFilter;

pub(crate) fn init() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let filter = match EnvFilter::try_from_default_env() {
        Ok(filter) => filter,
        Err(_) => EnvFilter::new("info,qianlier=debug,tunnel_gateway=debug,proxy=info"),
    };

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .with_level(true)
        .with_thread_names(true)
        .compact()
        .try_init()
}
