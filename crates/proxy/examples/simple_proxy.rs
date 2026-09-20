//! A simple example demonstrating how to use the proxy library.
//!
//! Run with: cargo run --example simple_proxy
//!
//! Then test with:
//!   curl -x http://localhost:8080 http://httpbin.org/get

use proxy::{ProxyConfig, ProxyOptions, ProxyRuntime, TrafficRecord};
use std::time::Duration;
use tracing::{Level, info};
use tracing_subscriber::FmtSubscriber;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let subscriber = FmtSubscriber::builder()
        .with_max_level(Level::INFO)
        .finish();
    tracing::subscriber::set_global_default(subscriber)?;

    let config = ProxyConfig::builder()
        .http_port(8080)
        .https_port(8443)
        .max_clients(100)
        .capture_body(true)
        .build();

    let options = ProxyOptions::new(config).with_storage(false);

    info!("Starting proxy server on http://0.0.0.0:8080");
    info!("Press Ctrl+C to stop (or wait 60 seconds for auto-shutdown)");

    let runtime = ProxyRuntime::new(options, None).await?;
    let cancel_token = runtime.cancel_token();

    let (mut traffic_receiver, _notice_receiver) = runtime.run().await?;

    let _cancel_token = cancel_token.clone();
    let traffic_task = tokio::spawn(async move {
        let mut count = 0;
        while let Some(record) = traffic_receiver.recv().await {
            count += 1;
            print_traffic_summary(&record, count);
        }
    });

    tokio::time::sleep(Duration::from_secs(60)).await;

    info!("Shutting down...");
    runtime.shutdown();

    traffic_task.abort();

    info!("Proxy server stopped");
    Ok(())
}

fn print_traffic_summary(record: &TrafficRecord, count: usize) {
    let status = record
        .response
        .as_ref()
        .map(|r| r.status_code.to_string())
        .unwrap_or_else(|| "N/A".to_string());

    let duration = record
        .timing
        .total_duration_ms
        .map(|d| format!("{}ms", d))
        .unwrap_or_else(|| "N/A".to_string());

    info!(
        "[{}] {} {} {} - {} ({})",
        count,
        record.request.method,
        record.request.host.as_deref().unwrap_or("unknown"),
        record.request.path,
        status,
        duration
    );

    if let Ok(json) = record.to_json_pretty() {
        info!("Full record:\n{}", json);
    }
}
