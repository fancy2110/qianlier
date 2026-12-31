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
    RequestRecord, ResponseRecord, StampedTrafficRecord, TimingRecord, TrafficQuery,
    TrafficQueryBuilder, TrafficRecord, TrafficRecordSendError, TrafficRecordSender, TrafficSource,
    TrafficSummary, TunnelType,
};
pub use reverse_proxy::{ReverseProxyHandler, StaticFileServer, UpstreamHealth};
pub use rewrite::{RewriteAction, RewriteRule};
#[cfg(feature = "test-support")]
pub use server::ListenerBindGuard;
pub use server::{ProxyServer, ProxyServerBuilder};
pub use source_app::{ClientAppResolver, NoopClientAppResolver, SourceApp};
pub use storage::{RecordInstance, StoredTrafficRecord, TrafficStorage};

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
    #[cfg(feature = "test-support")]
    pub listener_bind_guard: Option<crate::server::ListenerBindGuard>,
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
            #[cfg(feature = "test-support")]
            listener_bind_guard: None,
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
            #[cfg(feature = "test-support")]
            listener_bind_guard: None,
        }
    }

    pub fn with_client_app_resolver(
        mut self,
        resolver: std::sync::Arc<dyn ClientAppResolver>,
    ) -> Self {
        self.client_app_resolver = Some(resolver);
        self
    }

    #[cfg(feature = "test-support")]
    pub fn with_listener_bind_guard(mut self, guard: crate::server::ListenerBindGuard) -> Self {
        self.listener_bind_guard = Some(guard);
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

#[doc(hidden)]
pub async fn persist_proxy_record(
    storage: &TrafficStorage,
    instances: &mut std::collections::HashMap<String, RecordInstance>,
    instance_generation: &mut Option<u64>,
    stamped: StampedTrafficRecord,
    dataset_epoch: &std::sync::atomic::AtomicU64,
) -> StoredTrafficRecord {
    persist_proxy_record_with_check_hook(
        storage,
        instances,
        instance_generation,
        stamped,
        dataset_epoch,
        || async {},
    )
    .await
}

async fn persist_proxy_record_with_check_hook<F, Fut>(
    storage: &TrafficStorage,
    instances: &mut std::collections::HashMap<String, RecordInstance>,
    instance_generation: &mut Option<u64>,
    stamped: StampedTrafficRecord,
    dataset_epoch: &std::sync::atomic::AtomicU64,
    after_generation_check: F,
) -> StoredTrafficRecord
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let _dataset = storage.lock_dataset().await;
    let dataset_generation = stamped.dataset_generation;
    let record = stamped.record;
    if dataset_epoch.load(std::sync::atomic::Ordering::Acquire) != dataset_generation {
        return StoredTrafficRecord {
            record,
            instance: None,
            dataset_generation,
        };
    }
    after_generation_check().await;
    if *instance_generation != Some(dataset_generation) {
        instances.clear();
        *instance_generation = Some(dataset_generation);
    }
    let existing = instances.get(&record.id).copied();
    let mut allow_untracked_save = existing.is_none();
    let instance = if let Some(instance) = existing {
        Some(instance)
    } else if instances.len() < storage.active_instance_capacity() {
        match TrafficStorage::new_record_instance() {
            Ok(instance) => match storage.reserve_record_instance(&record.id, instance).await {
                Ok(true) => {
                    instances.insert(record.id.clone(), instance);
                    Some(instance)
                }
                Ok(false) => None,
                Err(error) => {
                    allow_untracked_save = false;
                    warn!("Failed to reserve traffic record identity: {}", error);
                    None
                }
            },
            Err(error) => {
                allow_untracked_save = false;
                warn!("Failed to assign traffic record identity: {}", error);
                None
            }
        }
    } else {
        None
    };

    let persisted_instance = match instance {
        Some(instance) => match storage.save_with_instance(&record, instance).await {
            Ok(true) => Some(instance),
            Ok(false) => None,
            Err(error) => {
                warn!("Failed to save traffic record: {}", error);
                Some(instance)
            }
        },
        None if allow_untracked_save => {
            // Capacity exhaustion and disabled storage keep their original
            // untracked save behavior. Such publications carry no DB identity.
            if let Err(error) = storage.save(&record).await {
                warn!("Failed to save untracked traffic record: {}", error);
            }
            None
        }
        None => None,
    };

    StoredTrafficRecord {
        record,
        instance: persisted_instance,
        dataset_generation,
    }
}

fn spawn_storage_receiver(
    mut original_receiver: mpsc::UnboundedReceiver<StampedTrafficRecord>,
    storage: Arc<TrafficStorage>,
    dataset_epoch: Arc<std::sync::atomic::AtomicU64>,
) -> (
    mpsc::UnboundedReceiver<StoredTrafficRecord>,
    tokio::task::JoinHandle<()>,
) {
    let (sender, receiver) = mpsc::unbounded_channel();
    let worker = tokio::spawn(async move {
        let mut instances = std::collections::HashMap::new();
        let mut instance_generation = None;
        while let Some(record) = original_receiver.recv().await {
            let stored = persist_proxy_record(
                &storage,
                &mut instances,
                &mut instance_generation,
                record,
                &dataset_epoch,
            )
            .await;
            let finished_stream = stored
                .record
                .timing
                .network
                .as_ref()
                .is_some_and(|timing| timing.finished_stream);
            let id = stored.record.id.clone();
            if sender.send(stored).is_err() {
                break;
            }
            if finished_stream {
                instances.remove(&id);
            }
        }
    });
    (receiver, worker)
}

/// Test-support entry into the same storage receiver task used by
/// `run_with_identity`, without binding a proxy listener.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn spawn_storage_receiver_for_tests(
    input: mpsc::UnboundedReceiver<StampedTrafficRecord>,
    storage: Arc<TrafficStorage>,
    dataset_epoch: Arc<std::sync::atomic::AtomicU64>,
) -> (
    mpsc::UnboundedReceiver<StoredTrafficRecord>,
    tokio::task::JoinHandle<()>,
) {
    spawn_storage_receiver(input, storage, dataset_epoch)
}

pub struct ProxyRuntime {
    server: ProxyServer,
    storage: Arc<TrafficStorage>,
    dataset_epoch: Arc<std::sync::atomic::AtomicU64>,
    cancel_token: CancellationToken,
}

impl ProxyRuntime {
    pub async fn new(
        options: ProxyOptions,
        cert_cache: Option<Arc<crate::ca::CertCache>>,
    ) -> ProxyResult<Self> {
        Self::new_with_epoch(
            options,
            cert_cache,
            Arc::new(std::sync::atomic::AtomicU64::new(0)),
        )
        .await
    }

    pub async fn new_with_epoch(
        options: ProxyOptions,
        cert_cache: Option<Arc<crate::ca::CertCache>>,
        dataset_epoch: Arc<std::sync::atomic::AtomicU64>,
    ) -> ProxyResult<Self> {
        ensure_crypto_provider();

        // When storage is disabled, TrafficStorage carries no connection and
        // short-circuits every write, so the capture hot path does zero
        // persistence work (no in-memory SQLite, no per-record JSON).
        let storage = Arc::new(TrafficStorage::new(options.config.storage_config.clone()).await?);

        let mut builder = ProxyServerBuilder::new()
            .config(options.config)
            .storage(storage.clone())
            .policy(options.policy)
            .dataset_epoch(dataset_epoch.clone());
        if let Some(cc) = cert_cache {
            builder = builder.cert_cache(cc);
        }
        if let Some(policy) = options.mitm_policy {
            builder = builder.mitm_policy(policy);
        }
        if let Some(resolver) = options.client_app_resolver {
            builder = builder.client_app_resolver(resolver);
        }
        #[cfg(feature = "test-support")]
        if let Some(guard) = options.listener_bind_guard {
            builder = builder.listener_bind_guard(guard);
        }
        let server = builder.build();

        let cancel_token = CancellationToken::new();

        Ok(Self {
            server,
            storage,
            dataset_epoch,
            cancel_token,
        })
    }

    pub fn storage(&self) -> &Arc<TrafficStorage> {
        &self.storage
    }

    pub fn cancel_token(&self) -> CancellationToken {
        self.cancel_token.clone()
    }

    /// Compatibility relay for callers which do not own the backend
    /// publication contract. The active Qianlier service uses
    /// `run_with_identity` so it can preserve note ownership end to end.
    pub async fn run(
        &self,
    ) -> ProxyResult<(
        mpsc::UnboundedReceiver<TrafficRecord>,
        mpsc::UnboundedReceiver<crate::notice::ProxyNotice>,
    )> {
        let (mut stored_receiver, notice_receiver) = self.run_with_identity().await?;
        let (sender, receiver) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(stored) = stored_receiver.recv().await {
                if sender.send(stored.record).is_err() {
                    break;
                }
            }
        });
        Ok((receiver, notice_receiver))
    }

    pub async fn run_with_identity(
        &self,
    ) -> ProxyResult<(
        mpsc::UnboundedReceiver<StoredTrafficRecord>,
        mpsc::UnboundedReceiver<crate::notice::ProxyNotice>,
    )> {
        info!("Inner server starting...");
        let (traffic_receiver, notice_receiver) =
            self.server.start_stamped(self.cancel_token.clone()).await?;

        let storage = self.storage.clone();
        let dataset_epoch = self.dataset_epoch.clone();
        let (storage_receiver, _storage_worker) =
            spawn_storage_receiver(traffic_receiver, storage, dataset_epoch);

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
    use crate::record::RequestRecord;
    use std::collections::HashMap;

    fn synthetic_record() -> TrafficRecord {
        let request = RequestRecord {
            method: "GET".to_owned(),
            uri: "https://same.example.test/item".to_owned(),
            scheme: Some("https".to_owned()),
            host: Some("same.example.test".to_owned()),
            path: "/item".to_owned(),
            query: None,
            headers: HashMap::new(),
            body: None,
            content_type: None,
            content_length: None,
        };
        TrafficRecord::new(
            request,
            "127.0.0.1:10000".parse().expect("client addr"),
            "127.0.0.1:443".parse().expect("server addr"),
        )
    }

    fn stamped(record: TrafficRecord, dataset_generation: u64) -> StampedTrafficRecord {
        StampedTrafficRecord {
            record,
            dataset_generation,
        }
    }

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

    #[tokio::test]
    async fn publication_relay_keeps_replacement_identity_with_sql_row() {
        let (old_storage, new_storage) = TrafficStorage::shared_memory_pair_for_tests(8).await;
        let record_a = synthetic_record();
        let id = record_a.id.clone();
        let dataset_epoch = std::sync::atomic::AtomicU64::new(41);
        let mut old_generation = None;
        let mut new_generation = None;
        let mut old_runtime = HashMap::new();
        let pending_a = persist_proxy_record(
            &old_storage,
            &mut old_runtime,
            &mut old_generation,
            stamped(record_a.clone(), 41),
            &dataset_epoch,
        )
        .await;
        assert_eq!(pending_a.dataset_generation, 41);
        let old_instance = pending_a.instance.expect("A persisted identity");

        // A second runtime accepts a synthetic same-ID replacement and writes
        // B before either envelope is released to the publication channel.
        old_storage
            .clear_dataset(|| async {
                dataset_epoch.store(42, std::sync::atomic::Ordering::Release);
                Ok::<(), ()>(())
            })
            .await
            .expect("clear dataset gate");
        let mut new_runtime = HashMap::new();
        let mut record_b = record_a;
        record_b.request.path = "/replacement".to_owned();
        let pending_b = persist_proxy_record(
            &new_storage,
            &mut new_runtime,
            &mut new_generation,
            stamped(record_b.clone(), 42),
            &dataset_epoch,
        )
        .await;
        assert_eq!(pending_b.dataset_generation, 42);
        let new_instance = pending_b.instance.expect("B persisted identity");
        assert!(new_instance.is_newer_than(old_instance));

        assert!(
            old_storage
                .update_notes_for_instance(&id, old_instance, Some("late A"))
                .await
                .is_err()
        );
        let before_publish = new_storage
            .get(&id)
            .await
            .expect("read SQL B")
            .expect("B row");
        assert_eq!(before_publish.request.path, "/replacement");
        assert_eq!(before_publish.metadata.notes, None);

        let (sender, mut receiver) = mpsc::unbounded_channel();
        sender.send(pending_b).expect("queue B publication");
        let published_b = receiver.recv().await.expect("receive B publication");
        assert_eq!(published_b.instance, Some(new_instance));
        assert_eq!(published_b.dataset_generation, 42);
        assert_eq!(published_b.record.request.path, "/replacement");

        assert!(
            new_storage
                .update_notes_for_instance(&id, new_instance, Some("B note"))
                .await
                .expect("B notes")
        );
        let after_publish = new_storage
            .get(&id)
            .await
            .expect("read SQL B notes")
            .expect("B row");
        assert_eq!(after_publish.metadata.notes.as_deref(), Some("B note"));

        // The original runtime can continue its same logical record only with
        // its original credential; it cannot reserve itself over B.
        let mut late_a = old_runtime;
        let mut record_a_update = synthetic_record();
        record_a_update.id = id.clone();
        assert_eq!(
            persist_proxy_record(
                &old_storage,
                &mut late_a,
                &mut old_generation,
                stamped(record_a_update, 41),
                &dataset_epoch,
            )
            .await
            .instance,
            None
        );
        let final_row = new_storage
            .get(&id)
            .await
            .expect("read final B")
            .expect("B row");
        assert_eq!(final_row.request.path, "/replacement");
        assert_eq!(final_row.metadata.notes.as_deref(), Some("B note"));
    }

    #[tokio::test]
    async fn publication_epoch_survives_save_success_failure_and_no_token() {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let storage = TrafficStorage::memory_for_tests(1).await;
            let dataset_epoch = std::sync::atomic::AtomicU64::new(51);
            let mut instances = HashMap::new();
            let mut instance_generation = None;
            let saved = persist_proxy_record(
                &storage,
                &mut instances,
                &mut instance_generation,
                stamped(synthetic_record(), 51),
                &dataset_epoch,
            )
            .await;
            assert!(saved.instance.is_some());
            assert_eq!(saved.dataset_generation, 51);

            let untracked = persist_proxy_record(
                &storage,
                &mut instances,
                &mut instance_generation,
                stamped(synthetic_record(), 51),
                &dataset_epoch,
            )
            .await;
            assert_eq!(untracked.instance, None);
            assert_eq!(untracked.dataset_generation, 51);

            let failing_storage = TrafficStorage::memory_for_tests(2).await;
            failing_storage.reject_saves_for_tests().await;
            let mut failed_instances = HashMap::new();
            let mut failed_generation = None;
            let failed_record = synthetic_record();
            let failed_id = failed_record.id.clone();
            dataset_epoch.store(53, std::sync::atomic::Ordering::Release);
            let failed = persist_proxy_record(
                &failing_storage,
                &mut failed_instances,
                &mut failed_generation,
                stamped(failed_record, 53),
                &dataset_epoch,
            )
            .await;
            assert!(failed.instance.is_some());
            assert_eq!(failed.dataset_generation, 53);
            failing_storage.allow_saves_for_tests().await;
            let mut retry_record = synthetic_record();
            retry_record.id = failed_id.clone();
            let retried = persist_proxy_record(
                &failing_storage,
                &mut failed_instances,
                &mut failed_generation,
                stamped(retry_record, 53),
                &dataset_epoch,
            )
            .await;
            assert_eq!(retried.instance, failed.instance);
            assert!(
                failing_storage
                    .get(&retried.record.id)
                    .await
                    .expect("read retry")
                    .is_some()
            );
        })
        .await
        .expect("in-memory storage publication test timed out");
    }

    #[tokio::test]
    async fn clear_gate_rejects_delayed_first_save_without_touching_b_identity() {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let storage = TrafficStorage::memory_for_tests(8).await;
            let dataset_epoch = std::sync::atomic::AtomicU64::new(700);
            let old_a = synthetic_record();
            let old_id = old_a.id.clone();
            let old_a = stamped(old_a, 700);
            let mut old_instances = HashMap::new();
            let mut old_instance_generation = None;

            let mut b = synthetic_record();
            b.id = old_id.clone();
            b.request.path = "/B".into();
            let mut b_instances = HashMap::new();
            let mut b_instance_generation = None;
            let b = persist_proxy_record(
                &storage,
                &mut b_instances,
                &mut b_instance_generation,
                stamped(b, 701),
                &dataset_epoch,
            );
            // Advance through the same storage gate as a clear before B enters.
            storage
                .clear_dataset(|| async {
                    dataset_epoch.store(701, std::sync::atomic::Ordering::Release);
                    Ok::<(), ()>(())
                })
                .await
                .expect("clear dataset gate");
            let b = b.await;
            let b_instance = b.instance.expect("new generation B identity");

            let stale_same_id = persist_proxy_record(
                &storage,
                &mut old_instances,
                &mut old_instance_generation,
                old_a,
                &dataset_epoch,
            )
            .await;
            assert_eq!(stale_same_id.instance, None);
            let b_row = storage.get(&old_id).await.expect("read B").expect("B row");
            assert_eq!(b_row.request.path, "/B");
            assert!(
                storage
                    .update_notes_for_instance(&old_id, b_instance, Some("B note"))
                    .await
                    .expect("B note update")
            );
            let b_row = storage
                .get(&old_id)
                .await
                .expect("read B note")
                .expect("B row");
            assert_eq!(b_row.metadata.notes.as_deref(), Some("B note"));

            let distinct_old = synthetic_record();
            let distinct_id = distinct_old.id.clone();
            let mut distinct_generation = None;
            let stale_distinct = persist_proxy_record(
                &storage,
                &mut HashMap::new(),
                &mut distinct_generation,
                stamped(distinct_old, 700),
                &dataset_epoch,
            )
            .await;
            assert_eq!(stale_distinct.instance, None);
            assert!(
                storage
                    .get(&distinct_id)
                    .await
                    .expect("read stale ID")
                    .is_none()
            );
            assert_eq!(old_instances.get(&old_id), None);
        })
        .await
        .expect("delayed first-save test timed out");
    }

    #[tokio::test]
    async fn dataset_clear_waits_for_checked_sql_write_under_shared_gate() {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let storage = Arc::new(TrafficStorage::memory_for_tests(8).await);
            let dataset_epoch = Arc::new(std::sync::atomic::AtomicU64::new(810));
            let checked = Arc::new(tokio::sync::Notify::new());
            let release = Arc::new(tokio::sync::Notify::new());
            let record = synthetic_record();
            let id = record.id.clone();
            let write_storage = storage.clone();
            let write_epoch = dataset_epoch.clone();
            let write_checked = checked.clone();
            let write_release = release.clone();
            let write = tokio::spawn(async move {
                let mut instance_generation = None;
                persist_proxy_record_with_check_hook(
                    &write_storage,
                    &mut HashMap::new(),
                    &mut instance_generation,
                    stamped(record, 810),
                    &write_epoch,
                    || async move {
                        write_checked.notify_one();
                        write_release.notified().await;
                    },
                )
                .await
            });
            checked.notified().await;

            let clear_storage = storage.clone();
            let clear_epoch = dataset_epoch.clone();
            let (clear_tx, mut clear_rx) = tokio::sync::oneshot::channel();
            let clear = tokio::spawn(async move {
                clear_storage
                    .clear_dataset(|| async {
                        clear_epoch.store(811, std::sync::atomic::Ordering::Release);
                        Ok::<(), ()>(())
                    })
                    .await
                    .expect("clear dataset gate");
                let _ = clear_tx.send(());
            });
            tokio::task::yield_now().await;
            assert!(
                clear_rx.try_recv().is_err(),
                "clear crossed the checked write"
            );
            release.notify_one();
            let written = write.await.expect("write task");
            assert!(written.instance.is_some());
            clear_rx.await.expect("clear completed after SQL write");
            clear.await.expect("clear task");
            assert_eq!(
                dataset_epoch.load(std::sync::atomic::Ordering::Acquire),
                811
            );
            assert!(
                storage
                    .get(&id)
                    .await
                    .expect("historical row remains readable")
                    .is_some()
            );
            assert!(
                storage
                    .update_notes_for_instance(&id, written.instance.unwrap(), Some("late"))
                    .await
                    .is_err()
            );
        })
        .await
        .expect("gated clear interleaving timed out");
    }
}
