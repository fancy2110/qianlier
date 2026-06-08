use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::ca::CertCache;
use crate::config::ProxyConfig;
use crate::error::ProxyResult;
use crate::forwarder::HttpsForwarder;
use crate::pipeline::builtin::logging::LoggingMiddleware;
use crate::pipeline::builtin::metrics::MetricsMiddleware;
use crate::pipeline::middleware::Pipeline;
use crate::protocol::http1::Http1Handler;
use crate::protocol::handler::ProtocolRegistry;
use crate::record::TrafficRecord;
use crate::storage::TrafficStorage;

/// The unified proxy engine — single public entry point for creating, starting,
/// and stopping the proxy server. Replaces the old ProxyRuntime + ProxyServer.
pub struct ProxyEngine {
    config: ProxyConfig,
    registry: ProtocolRegistry,
    pipeline: Pipeline,
    forwarder: Arc<HttpsForwarder>,
    storage: Arc<TrafficStorage>,
    cert_cache: Option<Arc<CertCache>>,
    cancel_token: CancellationToken,
}

impl ProxyEngine {
    /// Create a new builder
    pub fn builder() -> ProxyEngineBuilder {
        ProxyEngineBuilder::default()
    }

    /// Start the proxy engine, returns a traffic record receiver
    pub async fn start(self) -> ProxyResult<mpsc::UnboundedReceiver<TrafficRecord>> {
        let mut server_builder = crate::server::ProxyServerBuilder::new()
            .config(self.config.clone())
            .storage(self.storage.clone());

        if let Some(ref cc) = self.cert_cache {
            server_builder = server_builder.cert_cache(cc.clone());
        }

        let server = server_builder.build();
        let traffic_rx = server.start(self.cancel_token.clone()).await?;

        info!(
            "ProxyEngine started: http={:?}, https={:?}, middlewares={}, protocols={}",
            self.config.http_port,
            self.config.https_port,
            self.pipeline.len(),
            self.registry.handler_count(),
        );

        Ok(traffic_rx)
    }

    /// Graceful shutdown
    pub fn shutdown(&self) {
        self.cancel_token.cancel();
    }

    /// Get the configured storage
    pub fn storage(&self) -> &Arc<TrafficStorage> {
        &self.storage
    }

    /// Get the cancel token
    pub fn cancel_token(&self) -> CancellationToken {
        self.cancel_token.clone()
    }
}

/// Builder for ProxyEngine — constructs with sensible defaults
#[derive(Default)]
pub struct ProxyEngineBuilder {
    config: Option<ProxyConfig>,
    registry: Option<ProtocolRegistry>,
    pipeline: Option<Pipeline>,
    forwarder: Option<Arc<HttpsForwarder>>,
    storage: Option<TrafficStorage>,
    cert_cache: Option<Arc<CertCache>>,
}

impl ProxyEngineBuilder {
    pub fn with_config(mut self, config: ProxyConfig) -> Self {
        self.config = Some(config);
        self
    }

    pub fn with_registry(mut self, registry: ProtocolRegistry) -> Self {
        self.registry = Some(registry);
        self
    }

    pub fn with_pipeline(mut self, pipeline: Pipeline) -> Self {
        self.pipeline = Some(pipeline);
        self
    }

    pub fn with_forwarder(mut self, forwarder: Arc<HttpsForwarder>) -> Self {
        self.forwarder = Some(forwarder);
        self
    }

    pub fn with_storage(mut self, storage: TrafficStorage) -> Self {
        self.storage = Some(storage);
        self
    }

    pub fn with_cert_cache(mut self, cert_cache: Arc<CertCache>) -> Self {
        self.cert_cache = Some(cert_cache);
        self
    }

    /// Build the engine with defaults for any unset fields
    pub async fn build(self) -> ProxyResult<ProxyEngine> {
        let config = self.config.unwrap_or_default();
        let config_arc = Arc::new(config.clone());

        let storage = match self.storage {
            Some(s) => Arc::new(s),
            None => Arc::new(TrafficStorage::new_in_memory().await?),
        };

        let forwarder = match self.forwarder {
            Some(f) => f,
            None => Arc::new(crate::forwarder::create_forwarder(&config_arc).await?),
        };

        let registry = self
            .registry
            .unwrap_or_else(|| {
                ProtocolRegistry::new()
                    .register(Http1Handler::new(forwarder.clone()))
            });

        let pipeline = self
            .pipeline
            .unwrap_or_else(|| {
                Pipeline::new()
                    .add(LoggingMiddleware::new())
                    .add(MetricsMiddleware::new())
            });

        Ok(ProxyEngine {
            config,
            registry,
            pipeline,
            forwarder,
            storage,
            cert_cache: self.cert_cache,
            cancel_token: CancellationToken::new(),
        })
    }
}


