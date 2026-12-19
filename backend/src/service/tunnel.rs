//! Tunnel gateway service — bridges mobile device tunnel connections
//! into the Qianlier proxy engine.

use std::io::BufReader;
use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tokio_rustls::TlsAcceptor;
use tracing::{debug, error, info, warn};

use tunnel_gateway::{SessionManager, TransparentIngress, TunnelAcceptor};

use crate::model::traffic::TrafficRecord;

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

/// The tunnel gateway service handle.
pub struct TunnelService {
    config: RwLock<TunnelConfig>,
    state: RwLock<TunnelGatewayState>,
    session_manager: Arc<SessionManager>,
    cancel_tx: tokio::sync::watch::Sender<bool>,
    traffic_tx: broadcast::Sender<TrafficRecord>,
}

impl TunnelService {
    pub fn new(config: TunnelConfig, traffic_tx: broadcast::Sender<TrafficRecord>) -> Self {
        let (cancel_tx, _) = tokio::sync::watch::channel(false);
        Self {
            config: RwLock::new(config),
            state: RwLock::new(TunnelGatewayState::Idle),
            // Persist paired devices under the shared Qianlier data directory
            // so pairings survive app restarts.
            session_manager: Arc::new(SessionManager::with_data_dir(crate::settings::config_dir())),
            cancel_tx,
            traffic_tx,
        }
    }

    // ── Accessors ──

    pub fn session_manager(&self) -> Arc<SessionManager> {
        self.session_manager.clone()
    }

    /// Current lifecycle state.
    pub fn state(&self) -> TunnelGatewayState {
        *self.state.read().unwrap()
    }

    pub fn bind_policy(&self) -> BindPolicy {
        self.config.read().unwrap().bind_policy.clone()
    }

    pub fn set_bind_policy(&self, bind_policy: BindPolicy) -> anyhow::Result<()> {
        let current = self.state();
        if current != TunnelGatewayState::Idle && current != TunnelGatewayState::Failed {
            info!(
                target: "qianlier_tunnel",
                current_state = current.as_str(),
                requested_host = %bind_policy.host,
                requested_port = bind_policy.port,
                "tunnel.gateway.bind_policy.rejected_active"
            );
            anyhow::bail!("gateway must be idle before changing bind address");
        }
        bind_policy.validate()?;
        let mut config = self.config.write().unwrap();
        info!(
            target: "qianlier_tunnel",
            host = %bind_policy.host,
            port = bind_policy.port,
            "tunnel.gateway.bind_policy.updated"
        );
        config.bind_policy = bind_policy;
        Ok(())
    }

    /// Atomically update the state and log the transition.
    fn set_state(&self, new: TunnelGatewayState) {
        let mut s = self.state.write().unwrap();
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

    /// Start the tunnel gateway listener.
    ///
    pub async fn start(&self) -> anyhow::Result<()> {
        {
            let current = self.state();
            if current != TunnelGatewayState::Idle && current != TunnelGatewayState::Failed {
                anyhow::bail!("gateway is already {}", current.as_str());
            }
        }

        self.set_state(TunnelGatewayState::Starting);
        let started_at = std::time::Instant::now();
        if let Err(error) = self.cancel_tx.send(false) {
            debug!(target: "qianlier_tunnel", %error, "tunnel.cancel_reset.no_receiver");
        }
        let config = self.config.read().unwrap().clone();

        // Validate bind policy
        if let Err(e) = config.bind_policy.validate() {
            error!(
                target: "qianlier_tunnel",
                host = %config.bind_policy.host,
                port = config.bind_policy.port,
                error = %e,
                "tunnel.gateway.bind_validation_failed"
            );
            self.set_state(TunnelGatewayState::Failed);
            return Err(e);
        }

        let bind_addr = match config.bind_policy.to_socket_addr() {
            Ok(a) => a,
            Err(e) => {
                error!(
                    target: "qianlier_tunnel",
                    host = %config.bind_policy.host,
                    port = config.bind_policy.port,
                    error = %e,
                    "tunnel.gateway.bind_address_invalid"
                );
                self.set_state(TunnelGatewayState::Failed);
                return Err(e);
            }
        };

        // Build TLS
        let tls_config = match build_tls_config(&config) {
            Ok(cfg) => cfg,
            Err(e) => {
                error!(
                    target: "qianlier_tunnel",
                    error = %e,
                    "tunnel.gateway.tls_config_failed"
                );
                self.set_state(TunnelGatewayState::Failed);
                return Err(e);
            }
        };

        let tls_acceptor = TlsAcceptor::from(Arc::new(tls_config));

        // Traffic channel: tunnel-gateway → app broadcast
        let (tunnel_tx, mut tunnel_rx) =
            tokio::sync::mpsc::unbounded_channel::<proxy::TrafficRecord>();

        let ingress = Arc::new(TransparentIngress::new(tunnel_tx));

        let acceptor = TunnelAcceptor::new(
            bind_addr,
            tls_acceptor,
            self.session_manager.clone(),
            ingress,
        );

        // Relay: tunnel records → app broadcast channel
        let traffic_tx = self.traffic_tx.clone();
        tokio::spawn(async move {
            info!(target: "qianlier_tunnel", "tunnel.gateway.traffic_relay.started");
            let mut count = 0u64;
            while let Some(record) = tunnel_rx.recv().await {
                count += 1;
                debug!(
                    target: "qianlier_tunnel",
                    record_id = %record.id,
                    device_id = ?record.metadata.device_id,
                    connection_id = ?record.metadata.connection_id,
                    tunnel_type = ?record.metadata.tunnel_type,
                    "tunnel.gateway.record.emit"
                );
                if traffic_tx
                    .send(TrafficRecord::Proxy(Box::new(record)))
                    .is_err()
                {
                    break;
                }
            }
            info!(
                target: "qianlier_tunnel",
                records = count,
                "tunnel.gateway.traffic_relay.stopped"
            );
        });

        // Cancel mechanism
        let mut cancel_rx = self.cancel_tx.subscribe();
        tokio::spawn(async move {
            let cancel_token = tokio_util::sync::CancellationToken::new();
            let token_clone = cancel_token.clone();
            tokio::spawn(async move {
                loop {
                    if cancel_rx.changed().await.is_err() || *cancel_rx.borrow() {
                        token_clone.cancel();
                        break;
                    }
                }
            });
            if let Err(e) = acceptor.serve(cancel_token).await {
                error!(
                    target: "qianlier_tunnel",
                    error = %e,
                    "tunnel.gateway.acceptor_failed"
                );
            }
        });

        info!(
            target: "qianlier_tunnel",
            address = %bind_addr,
            elapsed_ms = started_at.elapsed().as_millis(),
            "tunnel.gateway.started"
        );
        self.set_state(TunnelGatewayState::Listening);
        Ok(())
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
        if self.state() == TunnelGatewayState::Idle {
            debug!(target: "qianlier_tunnel", "tunnel.gateway.stop.ignored_idle");
            return;
        }
        let started_at = std::time::Instant::now();
        self.set_state(TunnelGatewayState::Stopping);
        if self.cancel_tx.send(true).is_err() {
            warn!(target: "qianlier_tunnel", "tunnel.gateway.stop.cancel_channel_closed");
        }
        self.set_state(TunnelGatewayState::Idle);
        info!(
            target: "qianlier_tunnel",
            elapsed_ms = started_at.elapsed().as_millis(),
            "tunnel.gateway.stopped"
        );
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
            let mut cert_reader = BufReader::new(std::fs::File::open(cert_path)?);
            let certs = rustls_pemfile::certs(&mut cert_reader).collect::<Result<Vec<_>, _>>()?;
            let mut key_reader = BufReader::new(std::fs::File::open(key_path)?);
            let key = rustls_pemfile::private_key(&mut key_reader)?
                .ok_or_else(|| anyhow::anyhow!("no private key found"))?;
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

            let mut cert_reader = BufReader::new(cert_pem_str.as_bytes());
            let certs = rustls_pemfile::certs(&mut cert_reader).collect::<Result<Vec<_>, _>>()?;
            let mut key_reader = BufReader::new(key_pem_str.as_bytes());
            let key = rustls_pemfile::private_key(&mut key_reader)?
                .ok_or_else(|| anyhow::anyhow!("no private key"))?;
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
