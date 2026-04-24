use std::sync::Arc;

use gpui::{App, Global};
use proxy::reexports::{CancellationToken, mpsc};
use proxy::{ProxyConfig, ProxyOptions, TrafficRecord, start_proxy};
pub use settings::DaoSettings;
use tracing::{debug, error, info};

pub struct ProxyService {
    is_running: bool,
    cancel_token: Option<CancellationToken>,
    tokio_runtime: Option<Arc<tokio::runtime::Runtime>>,
    traffic_tx: mpsc::UnboundedSender<TrafficRecord>,
    traffic_rx: Option<mpsc::UnboundedReceiver<TrafficRecord>>,
}

impl Global for ProxyService {}

impl ProxyService {
    pub fn init(cx: &mut App) {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => Some(Arc::new(rt)),
            Err(err) => {
                error!("Failed to build tokio runtime: {}", err);
                None
            }
        };

        let (traffic_tx, traffic_rx) = mpsc::unbounded_channel();

        let service = Self {
            is_running: false,
            cancel_token: None,
            tokio_runtime: runtime,
            traffic_tx,
            traffic_rx: Some(traffic_rx),
        };

        cx.set_global::<ProxyService>(service);
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn global_mut(cx: &mut App) -> &mut Self {
        cx.global_mut::<Self>()
    }

    pub fn is_running(&self) -> bool {
        self.is_running
    }

    /// Take the traffic receiver. Can only be called once;
    /// subsequent calls return None.
    pub fn take_traffic_receiver(&mut self) -> Option<mpsc::UnboundedReceiver<TrafficRecord>> {
        self.traffic_rx.take()
    }

    /// Start the proxy using the provided DaoSettings.
    /// The caller is responsible for reading DaoSettings from the global
    /// before taking `&mut ProxyService`, to avoid double-borrow conflicts.
    pub fn start(&mut self, settings: &DaoSettings) {
        if self.is_running {
            info!("Proxy service is already running, skipping start");
            return;
        }

        let runtime = match &self.tokio_runtime {
            Some(rt) => rt.clone(),
            None => {
                error!("Cannot start proxy: tokio runtime is not available");
                return;
            }
        };

        let config = ProxyConfig::from_dao_settings(settings);
        let storage_enabled = settings.storage_enabled;

        let cancel_token = CancellationToken::new();
        self.cancel_token = Some(cancel_token.clone());

        let traffic_tx = self.traffic_tx.clone();

        info!(
            "Starting proxy service on HTTP:{:?} HTTPS:{:?}",
            config.http_port, config.https_port
        );

        runtime.spawn(async move {
            let options = ProxyOptions::new(config).with_storage(storage_enabled);

            let proxy_runtime = match start_proxy(options).await {
                Ok(runtime) => runtime,
                Err(e) => {
                    error!("Failed to start proxy: {}", e);
                    return;
                }
            };

            info!("start run proxy runtime");
            let mut receiver = match proxy_runtime.run().await {
                Ok(rx) => rx,
                Err(e) => {
                    error!("Failed to run proxy: {}", e);
                    return;
                }
            };

            info!("Proxy service started, forwarding traffic records to UI !!!");

            loop {
                tokio::select! {
                    _ = cancel_token.cancelled() => {
                        info!("Proxy service received cancel signal");
                        proxy_runtime.shutdown();
                        break;
                    }
                    record = receiver.recv() => {
                        match record {
                            Some(record) => {
                                debug!(
                                    "Traffic: {} {} {}",
                                    record.request.method,
                                    record.request.host.as_deref().unwrap_or("-"),
                                    record.request.path
                                );
                                if traffic_tx.send(record).is_err() {
                                    info!("Traffic receiver dropped, stopping proxy");
                                    proxy_runtime.shutdown();
                                    break;
                                }
                            }
                            None => {
                                info!("Proxy traffic stream ended");
                                break;
                            }
                        }
                    }
                }
            }
        });

        self.is_running = true;
        info!("Proxy service marked as running");
    }

    /// Stop the proxy gracefully.
    pub fn stop(&mut self) {
        if !self.is_running {
            return;
        }

        info!("Stopping proxy service...");

        if let Some(token) = self.cancel_token.take() {
            token.cancel();
        }

        self.is_running = false;
        info!("Proxy service stopped");
    }
}
