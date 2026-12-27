#![allow(dead_code)]
mod body;
pub mod breakpoint;
pub mod ca;
pub mod cache;
mod config;
mod constants;
pub mod cookie;
pub mod dns_spoof;
mod engine;
mod error;
mod executor;
mod filter;
mod filter_model;
pub mod fixtures;
mod form_data;
mod forwarder;
mod h3_server;
mod handler;
pub mod har;
pub mod ingress;
mod load_balance;
mod map;
pub mod metrics;
pub mod mitm_policy;
pub mod mock;
mod no_cache;
pub mod notice;
mod persistence;
mod pipeline;
mod protocol;
pub mod query;
mod record;
mod repeat;
pub mod request_script;
mod reverse_proxy;
mod rewrite;
mod server;
pub mod source_app;
mod storage;
mod throttle;
pub mod timing;
mod transport;
pub mod tunnel;
pub mod types;
pub mod websocket;
mod ws_upgrade;

pub use body::{BoxBody, CapturedBody, RequestBody, ResponseBody};
pub use cache::{
    CacheConfig, CacheEntry, InMemoryCache, build_cache_key, extract_response_entry, is_cacheable,
};
pub use config::{
    LocalCertPage, ProxyConfig, ProxyConfigBuilder, ProxyProtocol, ReverseProxyConfig, RoutingRule,
    StorageConfig, StorageConfigBuilder,
};
pub use constants::*;
pub use engine::{ProxyEngine, ProxyEngineBuilder};
pub use error::{ProxyError, ProxyResult};
pub use executor::{LocalExecutor, TokioTimer};
pub use filter::ProxyFilter;
pub use fixtures::{FixtureBody, FixtureIngress, TrafficScenario, scenario, traffic_scenarios};
pub use forwarder::{ForwardRequest, HttpsForwarder, create_forwarder};
pub use h3_server::{H3Server, H3ServerBuilder};
pub use handler::{HttpMessageHandler, HttpMessageHandlerBuilder};
pub use ingress::IngressStream;
pub use load_balance::{
    LoadBalance, LoadBalanceStrategy, RandomBalance, RoundRobin, Upstream, UpstreamConfig,
};
pub use map::{MapLocalRule, MapRemoteRule};
pub use notice::ProxyNotice;
pub use record::{
    BodyContent, BodyRecord, InspectionMode, MetadataRecord, QueryOrderBy, QueryResult,
    RequestRecord, ResponseRecord, TimingRecord, TrafficQuery, TrafficQueryBuilder, TrafficRecord,
    TrafficSource, TrafficSummary, TunnelType,
};
pub use reverse_proxy::{ReverseProxyHandler, StaticFileServer, UpstreamHealth};
pub use rewrite::{RewriteAction, RewriteRule};
pub use server::{ProxyServer, ProxyServerBuilder};
pub use source_app::{ClientAppResolver, NoopClientAppResolver, SourceApp};
pub use storage::TrafficStorage;

pub mod reexports {
    pub use bytes::Bytes;
    pub use http::{HeaderMap, Method, Request, Response, StatusCode, Uri, Version};
    pub use hyper::body::Incoming;
    pub use tokio::sync::mpsc;
    pub use tokio_util::sync::CancellationToken;
}

use rustls::crypto::CryptoProvider;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

/// Ensure a rustls CryptoProvider is installed.
/// This is idempotent — if a provider is already installed, this is a no-op.
/// Must be called before any rustls operations (TLS config, forwarder creation, etc.).
pub fn ensure_crypto_provider() {
    if CryptoProvider::get_default().is_none() {
        if let Err(_) =
            CryptoProvider::install_default(rustls::crypto::aws_lc_rs::default_provider())
        {
            // Another thread installed it between our check and install — that's fine.
        }
    }
}

pub struct ProxyOptions {
    pub config: ProxyConfig,
    pub storage_enabled: bool,
    pub policy: ProxyPolicyConfig,
    /// Exact HTTPS host policy. The default empty list forwards opaque tunnels.
    pub mitm_policy: Option<mitm_policy::SharedMitmPolicy>,
    /// Optional platform resolver attributing each connection to its local
    /// originating application (macOS `libproc`); defaults to no-op.
    pub client_app_resolver: Option<std::sync::Arc<dyn ClientAppResolver>>,
}

#[derive(Debug, Clone, Default)]
pub struct ProxyPolicyConfig {
    pub request_scripts: Vec<request_script::RequestScript>,
    pub rewrite_rules: Vec<RewriteRule>,
    pub breakpoint_rules: Vec<breakpoint::BreakpointRule>,
    pub map_local_rules: Vec<MapLocalRule>,
    pub map_remote_rules: Vec<MapRemoteRule>,
    pub dns_spoof_rules: Vec<dns_spoof::DnsSpoofRule>,
    pub throttle_enabled: bool,
    pub throttle_profile: String,
    pub no_cache_enabled: bool,
}

impl Default for ProxyOptions {
    fn default() -> Self {
        Self {
            config: ProxyConfig::default(),
            storage_enabled: true,
            policy: ProxyPolicyConfig::default(),
            mitm_policy: None,
            client_app_resolver: None,
        }
    }
}

impl ProxyOptions {
    pub fn new(config: ProxyConfig) -> Self {
        Self {
            config,
            storage_enabled: true,
            policy: ProxyPolicyConfig::default(),
            mitm_policy: None,
            client_app_resolver: None,
        }
    }

    pub fn with_client_app_resolver(
        mut self,
        resolver: std::sync::Arc<dyn ClientAppResolver>,
    ) -> Self {
        self.client_app_resolver = Some(resolver);
        self
    }

    pub fn with_storage(mut self, enabled: bool) -> Self {
        self.storage_enabled = enabled;
        self
    }

    pub fn with_policy(mut self, policy: ProxyPolicyConfig) -> Self {
        self.policy = policy;
        self
    }

    pub fn with_mitm_policy(mut self, policy: mitm_policy::SharedMitmPolicy) -> Self {
        self.mitm_policy = Some(policy);
        self
    }
}

pub struct ProxyRuntime {
    server: ProxyServer,
    storage: Arc<TrafficStorage>,
    cancel_token: CancellationToken,
}

impl ProxyRuntime {
    pub async fn new(
        options: ProxyOptions,
        cert_cache: Option<Arc<crate::ca::CertCache>>,
    ) -> ProxyResult<Self> {
        ensure_crypto_provider();

        // When storage is disabled, TrafficStorage carries no connection and
        // short-circuits every write, so the capture hot path does zero
        // persistence work (no in-memory SQLite, no per-record JSON).
        let storage = Arc::new(TrafficStorage::new(options.config.storage_config.clone()).await?);

        let mut builder = ProxyServerBuilder::new()
            .config(options.config)
            .storage(storage.clone())
            .policy(options.policy);
        if let Some(cc) = cert_cache {
            builder = builder.cert_cache(cc);
        }
        if let Some(policy) = options.mitm_policy {
            builder = builder.mitm_policy(policy);
        }
        if let Some(resolver) = options.client_app_resolver {
            builder = builder.client_app_resolver(resolver);
        }
        let server = builder.build();

        let cancel_token = CancellationToken::new();

        Ok(Self {
            server,
            storage,
            cancel_token,
        })
    }

    pub fn storage(&self) -> &Arc<TrafficStorage> {
        &self.storage
    }

    pub fn cancel_token(&self) -> CancellationToken {
        self.cancel_token.clone()
    }

    pub async fn run(
        &self,
    ) -> ProxyResult<(
        mpsc::UnboundedReceiver<TrafficRecord>,
        mpsc::UnboundedReceiver<crate::notice::ProxyNotice>,
    )> {
        info!("Inner server starting...");
        let (traffic_receiver, notice_receiver) =
            self.server.start(self.cancel_token.clone()).await?;

        let storage = self.storage.clone();
        let storage_receiver = {
            let (sender, receiver) = mpsc::unbounded_channel();

            let mut original_receiver = traffic_receiver;
            tokio::spawn(async move {
                while let Some(record) = original_receiver.recv().await {
                    if let Err(e) = storage.save(&record).await {
                        warn!("Failed to save traffic record: {}", e);
                    }
                    if sender.send(record).is_err() {
                        break;
                    }
                }
            });

            receiver
        };

        info!("Inner server started");
        Ok((storage_receiver, notice_receiver))
    }

    pub fn shutdown(&self) {
        info!("Shutting down proxy runtime...");
        self.server.cancel_breakpoints();
        self.cancel_token.cancel();
    }

    pub fn subscribe_breakpoints(
        &self,
    ) -> tokio::sync::broadcast::Receiver<breakpoint::BreakpointHit> {
        self.server.subscribe_breakpoints()
    }

    pub fn respond_breakpoint(
        &self,
        id: &str,
        decision: breakpoint::BreakpointDecision,
    ) -> anyhow::Result<()> {
        self.server.respond_breakpoint(id, decision)
    }
}

pub async fn start_proxy(options: ProxyOptions) -> ProxyResult<ProxyRuntime> {
    ensure_crypto_provider();
    ProxyRuntime::new(options, None).await
}

pub async fn start_simple_proxy(http_port: u16) -> ProxyResult<ProxyRuntime> {
    ensure_crypto_provider();
    let config = ProxyConfig::builder()
        .http_port(http_port)
        .https_port(http_port + 1)
        .build();

    let options = ProxyOptions::new(config);
    ProxyRuntime::new(options, None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_proxy_options_default() {
        let options = ProxyOptions::default();
        assert!(options.storage_enabled);
    }

    #[test]
    fn test_proxy_options_with_storage() {
        let options = ProxyOptions::default().with_storage(false);
        assert!(!options.storage_enabled);
    }

    #[test]
    fn test_proxy_config_builder() {
        let config = ProxyConfig::builder()
            .http_port(9090)
            .https_port(9443)
            .max_clients(100)
            .build();

        assert_eq!(config.http_port, Some(9090));
        assert_eq!(config.https_port, Some(9443));
        assert_eq!(config.max_clients, 100);
    }
}
