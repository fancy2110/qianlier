//! Tunnel gateway service — bridges mobile device tunnel connections
//! into the Qianlier proxy engine.

use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, RwLock};

use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tokio_rustls::TlsAcceptor;
use tracing::{debug, error, info};

use tunnel_gateway::{
    QueuedTunnelRecord, SessionManager, TransparentIngress, TunnelAcceptor, TunnelRecordSender,
};

use crate::model::traffic::{TrafficEpoch, TrafficPublication, TrafficRecord};

// ---------------------------------------------------------------------------
// Gateway lifecycle state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TunnelGatewayState {
    /// Not started.
    #[default]
    Idle,
    /// Building TLS config, binding listener.
    Starting,
    /// Listening for connections.
    Listening,
    /// One or more pairing sessions are active.
    Pairing,
    /// At least one active client session.
    Connected,
    /// Shutdown in progress.
    Stopping,
    /// A fatal error occurred. The payload is a human-readable message.
    Failed,
}

impl TunnelGatewayState {
    /// Serialised name matching the variant (for IPC).
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Starting => "starting",
            Self::Listening => "listening",
            Self::Pairing => "pairing",
            Self::Connected => "connected",
            Self::Stopping => "stopping",
            Self::Failed => "failed",
        }
    }
}

// ---------------------------------------------------------------------------
// Bind policy
// ---------------------------------------------------------------------------

/// Controls where the gateway listens.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BindPolicy {
    /// "127.0.0.1" (local-only, default) or "0.0.0.0" (LAN).
    pub host: String,
    pub port: u16,
}

impl Default for BindPolicy {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 9843,
        }
    }
}

impl BindPolicy {
    /// Build a `SocketAddr` from the policy.
    pub fn to_socket_addr(&self) -> anyhow::Result<SocketAddr> {
        let addr: SocketAddr = format!("{}:{}", self.host, self.port)
            .parse()
            .map_err(|_| anyhow::anyhow!("invalid bind address {}:{}", self.host, self.port))?;
        Ok(addr)
    }

    /// Check the port is available by attempting a temporary bind (best-effort).
    pub fn validate(&self) -> anyhow::Result<()> {
        match TcpListener::bind(format!("{}:{}", self.host, self.port)) {
            Ok(l) => {
                drop(l);
                Ok(())
            }
            Err(e) => Err(anyhow::anyhow!(
                "port {} is not available: {}",
                self.port,
                e
            )),
        }
    }
}

// ---------------------------------------------------------------------------
// Tunnel config
// ---------------------------------------------------------------------------

/// Configuration for the tunnel gateway.
#[derive(Debug, Clone, Default)]
pub struct TunnelConfig {
    pub bind_policy: BindPolicy,
    pub cert_path: Option<String>,
    pub key_path: Option<String>,
}

// ---------------------------------------------------------------------------
// Tunnel service
// ---------------------------------------------------------------------------

struct Running {
    stop: tokio_util::sync::DropGuard,
    task: tokio::task::JoinHandle<()>,
}

#[cfg(feature = "test-support")]
enum LaunchListener {
    Memory(tunnel_gateway::test_guard::TestGatewayListener),
    System(tokio::net::TcpListener),
}

/// The tunnel gateway service handle.
pub struct TunnelService {
    config: RwLock<TunnelConfig>,
    state: Arc<RwLock<TunnelGatewayState>>,
    session_manager: Arc<SessionManager>,
    running: tokio::sync::Mutex<Option<Running>>,
    traffic_tx: broadcast::Sender<TrafficPublication>,
    publication_epoch: std::sync::RwLock<TrafficEpoch>,
    #[cfg(feature = "test-support")]
    fixture_guard: Option<tunnel_gateway::test_guard::DeviceIoGuard>,
}

impl TunnelService {
    pub fn new(config: TunnelConfig, traffic_tx: broadcast::Sender<TrafficPublication>) -> Self {
        Self::with_session_manager(
            config,
            traffic_tx,
            Arc::new(SessionManager::with_data_dir(crate::settings::config_dir())),
            #[cfg(feature = "test-support")]
            None,
        )
    }

    /// Build a tunnel gateway with a memory-only session registry for UI fixtures.
    #[cfg(feature = "test-support")]
    pub fn for_ui_tests(
        config: TunnelConfig,
        traffic_tx: broadcast::Sender<TrafficPublication>,
        fixture_guard: tunnel_gateway::test_guard::DeviceIoGuard,
    ) -> Self {
        Self::with_session_manager(
            config,
            traffic_tx,
            Arc::new(SessionManager::new_with_device_io_guard(
                fixture_guard.clone(),
            )),
            Some(fixture_guard),
        )
    }

    /// Build an isolated UI fixture whose device registry lives in a test-owned directory.
    #[cfg(feature = "test-support")]
    pub fn for_ui_tests_with_data_dir(
        config: TunnelConfig,
        traffic_tx: broadcast::Sender<TrafficPublication>,
        data_dir: tunnel_gateway::test_guard::TestDeviceDataDir,
        fixture_guard: tunnel_gateway::test_guard::DeviceIoGuard,
    ) -> Self {
        Self::with_session_manager(
            config,
            traffic_tx,
            Arc::new(SessionManager::with_data_dir_guarded(
                data_dir.path().to_owned(),
                fixture_guard.clone(),
            )),
            Some(fixture_guard),
        )
    }

    fn with_session_manager(
        config: TunnelConfig,
        traffic_tx: broadcast::Sender<TrafficPublication>,
        session_manager: Arc<SessionManager>,
        #[cfg(feature = "test-support")] fixture_guard: Option<
            tunnel_gateway::test_guard::DeviceIoGuard,
        >,
    ) -> Self {
        Self {
            config: RwLock::new(config),
            state: Arc::new(RwLock::new(TunnelGatewayState::Idle)),
            session_manager,
            running: Default::default(),
            traffic_tx,
            publication_epoch: std::sync::RwLock::new(TrafficEpoch::new()),
            #[cfg(feature = "test-support")]
            fixture_guard,
        }
    }

    pub(crate) fn set_publication_epoch(&self, epoch: TrafficEpoch) {
        *self
            .publication_epoch
            .write()
            .unwrap_or_else(|error| error.into_inner()) = epoch;
    }

    // ── Accessors ──

    pub fn session_manager(&self) -> Arc<SessionManager> {
        self.session_manager.clone()
    }

    /// Current lifecycle state.
    pub fn state(&self) -> TunnelGatewayState {
        *self.state.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn bind_policy(&self) -> BindPolicy {
        self.config
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .bind_policy
            .clone()
    }

    /// Atomically update the state and log the transition.
    fn set_state(&self, new: TunnelGatewayState) {
        let mut s = self.state.write().unwrap_or_else(|e| e.into_inner());
        let old = *s;
        *s = new;
        if old != new {
            info!(
                target: "qianlier_tunnel",
                previous = old.as_str(),
                state = new.as_str(),
                "tunnel.gateway.state_changed"
            );
        }
    }

    // ── Lifecycle ──

    pub(crate) fn begin_pairing(
        &self,
        sessions: &SessionManager,
    ) -> Result<tunnel_gateway::PairingSession, String> {
        let state = self.state.read().unwrap_or_else(|e| e.into_inner());
        if !matches!(
            *state,
            TunnelGatewayState::Listening
                | TunnelGatewayState::Pairing
                | TunnelGatewayState::Connected
        ) || !std::ptr::eq(sessions, self.session_manager.as_ref())
        {
            return Err("Gateway must be listening before pairing".into());
        }
        sessions.start_pairing().map_err(|e| e.to_string())
    }

    pub async fn start_with_policy(&self, policy: BindPolicy) -> anyhow::Result<()> {
        self.start_inner(Some(policy)).await
    }

    /// Serialize policy selection, binding and shutdown. Publish Listening
    /// only once the OS has actually granted this exact socket.
    pub async fn start(&self) -> anyhow::Result<()> {
        self.start_inner(None).await
    }

    async fn start_inner(&self, policy: Option<BindPolicy>) -> anyhow::Result<()> {
        #[cfg(feature = "test-support")]
        if self
            .fixture_guard
            .as_ref()
            .is_some_and(|guard| guard.block(tunnel_gateway::test_guard::Boundary::ListenerBind))
        {
            anyhow::bail!("Tunnel listener bind is unavailable in this UI fixture");
        }
        let mut running = self.running.lock().await;
        if !matches!(
            self.state(),
            TunnelGatewayState::Idle | TunnelGatewayState::Failed
        ) {
            anyhow::bail!("gateway is already {}", self.state().as_str());
        }
        if let Some(policy) = policy {
            policy.to_socket_addr()?;
            anyhow::ensure!(policy.port != 0, "gateway port must be nonzero");
            self.config
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .bind_policy = policy;
        }
        self.set_state(TunnelGatewayState::Starting);
        match self.launch() {
            Ok(handle) => {
                *running = Some(handle);

                Ok(())
            }
            Err(error) => {
                self.set_state(TunnelGatewayState::Failed);
                Err(error)
            }
        }
    }

    fn launch(&self) -> anyhow::Result<Running> {
        let config = self
            .config
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let address = config.bind_policy.to_socket_addr()?;
        #[cfg(feature = "test-support")]
        let listener = if let Some(memory_gateway) = self
            .fixture_guard
            .as_ref()
            .and_then(tunnel_gateway::test_guard::DeviceIoGuard::memory_gateway)
        {
            LaunchListener::Memory(memory_gateway.bind(address)?)
        } else {
            let listener = TcpListener::bind(address)?;
            listener.set_nonblocking(true)?;
            LaunchListener::System(tokio::net::TcpListener::from_std(listener)?)
        };
        #[cfg(not(feature = "test-support"))]
        let listener = {
            let listener = TcpListener::bind(address)?;
            listener.set_nonblocking(true)?;
            tokio::net::TcpListener::from_std(listener)?
        };
        let tls = TlsAcceptor::from(Arc::new(build_tls_config(&config)?));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<QueuedTunnelRecord>();
        let ingress = Arc::new(TransparentIngress::new_with_sender(
            TunnelRecordSender::new(
                tx,
                self.publication_epoch
                    .read()
                    .unwrap_or_else(|error| error.into_inner())
                    .shared_counter(),
            ),
        ));
        #[cfg(feature = "test-support")]
        let mut acceptor = match listener {
            LaunchListener::Memory(listener) => TunnelAcceptor::new_with_test_listener(
                listener,
                tls,
                self.session_manager.clone(),
                ingress,
            ),
            LaunchListener::System(listener) => {
                TunnelAcceptor::new(listener, tls, self.session_manager.clone(), ingress)
            }
        };
        #[cfg(not(feature = "test-support"))]
        let mut acceptor =
            TunnelAcceptor::new(listener, tls, self.session_manager.clone(), ingress);
        let traffic = self.traffic_tx.clone();
        let cancel = tokio_util::sync::CancellationToken::new();
        let stop = cancel.clone().drop_guard();
        let state = self.state.clone();
        #[cfg(feature = "test-support")]
        let fixture_guard = self.fixture_guard.clone();
        self.set_state(TunnelGatewayState::Listening);
        let task = tokio::spawn(async move {
            #[cfg(feature = "test-support")]
            let _fixture_guard = fixture_guard;
            let relay = async move {
                while let Some(queued) = rx.recv().await {
                    if traffic
                        .send(TrafficPublication::with_generation(
                            TrafficRecord::Proxy(Box::new(queued.record)),
                            None,
                            queued.dataset_generation,
                        ))
                        .is_err()
                    {
                        debug!("No tunnel traffic subscribers");
                    }
                }
            };
            // The acceptor owns the last sender. Finish the relay after all connections close.
            let serve = async move { acceptor.serve(cancel).await };
            let (result, ()) = tokio::join!(serve, relay);
            if let Err(error) = result {
                *state.write().unwrap_or_else(|e| e.into_inner()) = TunnelGatewayState::Failed;
                error!(%error,"Tunnel listener failed");
            }
        });
        Ok(Running { stop, task })
    }

    /// Start the gateway when it is idle or recovering from a failed state.
    ///
    /// Returns `true` when this call started a listener and `false` when a
    /// usable listener/session was already active.
    pub async fn ensure_started(&self) -> anyhow::Result<bool> {
        match self.state() {
            TunnelGatewayState::Idle | TunnelGatewayState::Failed => {
                self.start().await?;
                Ok(true)
            }
            TunnelGatewayState::Listening
            | TunnelGatewayState::Pairing
            | TunnelGatewayState::Connected => Ok(false),
            TunnelGatewayState::Starting | TunnelGatewayState::Stopping => {
                anyhow::bail!("gateway is currently {}", self.state().as_str())
            }
        }
    }

    /// Stop the tunnel gateway.
    pub async fn stop(&self) {
        let mut running = self.running.lock().await;
        self.set_state(TunnelGatewayState::Stopping);
        self.session_manager.cancel_all_pairings();
        if let Some(Running { stop, task }) = running.take() {
            drop(stop);
            if let Err(error) = task.await {
                error!(%error,"Tunnel shutdown failed");
            }
        }
        self.set_state(TunnelGatewayState::Idle);
    }
}

// ---------------------------------------------------------------------------
// TLS helpers
// ---------------------------------------------------------------------------

fn build_tls_config(config: &TunnelConfig) -> anyhow::Result<rustls::ServerConfig> {
    // Ensure a crypto provider is installed before building TLS config.
    // This is idempotent — only installs if none is already installed.
    if let Err(provider) = rustls::crypto::CryptoProvider::install_default(
        rustls::crypto::aws_lc_rs::default_provider(),
    ) {
        debug!(
            target: "qianlier_tunnel",
            provider = ?provider,
            "tunnel.tls.crypto_provider_already_installed"
        );
    }

    match (&config.cert_path, &config.key_path) {
        (Some(cert_path), Some(key_path)) => {
            info!(
                target: "qianlier_tunnel",
                cert_path = %cert_path,
                key_path = %key_path,
                "tunnel.gateway.tls_config.load_files"
            );
            let certs = CertificateDer::pem_file_iter(cert_path)?.collect::<Result<Vec<_>, _>>()?;
            let key = PrivateKeyDer::from_pem_file(key_path)?;
            let mut cfg = rustls::ServerConfig::builder()
                .with_no_client_auth()
                .with_single_cert(certs, key)?;
            cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
            Ok(cfg)
        }
        _ => {
            info!(
                target: "qianlier_tunnel",
                "tunnel.gateway.tls_config.generate_self_signed"
            );
            let cert_key = rcgen::generate_simple_self_signed(vec!["qianlier.local".into()])?;
            let cert_pem_str = cert_key.cert.pem();
            let key_pem_str = cert_key.key_pair.serialize_pem();

            let certs = CertificateDer::pem_slice_iter(cert_pem_str.as_bytes())
                .collect::<Result<Vec<_>, _>>()?;
            let key = PrivateKeyDer::from_pem_slice(key_pem_str.as_bytes())?;
            let mut cfg = rustls::ServerConfig::builder()
                .with_no_client_auth()
                .with_single_cert(certs, key)?;
            cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
            Ok(cfg)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tunnel_gateway_state_default_is_idle() {
        assert_eq!(TunnelGatewayState::default(), TunnelGatewayState::Idle);
    }

    #[test]
    fn tunnel_gateway_state_as_str() {
        assert_eq!(TunnelGatewayState::Idle.as_str(), "idle");
        assert_eq!(TunnelGatewayState::Starting.as_str(), "starting");
        assert_eq!(TunnelGatewayState::Listening.as_str(), "listening");
        assert_eq!(TunnelGatewayState::Failed.as_str(), "failed");
    }

    #[test]
    fn bind_policy_validate_available_port() {
        // Pick an ephemeral port that is very likely free.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let policy = BindPolicy {
            host: "127.0.0.1".to_string(),
            port,
        };
        assert!(policy.validate().is_ok());
    }

    #[test]
    fn bind_policy_to_socket_addr() {
        let policy = BindPolicy {
            host: "127.0.0.1".to_string(),
            port: 9999,
        };
        let addr = policy.to_socket_addr().unwrap();
        assert_eq!(addr.to_string(), "127.0.0.1:9999");
    }

    #[test]
    fn tunnel_config_default() {
        let config = TunnelConfig::default();
        assert_eq!(config.bind_policy.host, "127.0.0.1");
        assert_eq!(config.bind_policy.port, 9843);
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod loopback;
