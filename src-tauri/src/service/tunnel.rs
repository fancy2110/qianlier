//! Tunnel gateway service — bridges mobile device tunnel connections
//! into the Qinlier proxy engine.

use std::io::BufReader;
use std::net::SocketAddr;
use std::sync::Arc;

use tokio::sync::broadcast;
use tokio_rustls::TlsAcceptor;
use tracing::{error, info};

use tunnel_gateway::{SessionManager, TransparentIngress, TunnelAcceptor};

use crate::model::traffic::TrafficRecord;

/// Configuration for the tunnel gateway.
#[derive(Debug, Clone)]
pub struct TunnelConfig {
    pub bind_addr: SocketAddr,
    pub cert_path: Option<String>,
    pub key_path: Option<String>,
}

impl Default for TunnelConfig {
    fn default() -> Self {
        Self {
            bind_addr: ([0, 0, 0, 0], 9843).into(),
            cert_path: None,
            key_path: None,
        }
    }
}

/// The tunnel gateway service handle.
pub struct TunnelService {
    config: TunnelConfig,
    session_manager: Arc<SessionManager>,
    cancel_tx: tokio::sync::watch::Sender<bool>,
    traffic_tx: broadcast::Sender<TrafficRecord>,
}

impl TunnelService {
    pub fn new(config: TunnelConfig, traffic_tx: broadcast::Sender<TrafficRecord>) -> Self {
        let (cancel_tx, _) = tokio::sync::watch::channel(false);
        Self {
            config,
            session_manager: Arc::new(SessionManager::new()),
            cancel_tx,
            traffic_tx,
        }
    }

    pub fn session_manager(&self) -> Arc<SessionManager> {
        self.session_manager.clone()
    }

    /// Start the tunnel gateway listener.
    pub async fn start(&self) -> anyhow::Result<bool> {
        let tls_config = match (&self.config.cert_path, &self.config.key_path) {
            (Some(cert_path), Some(key_path)) => {
                let mut cert_reader = BufReader::new(std::fs::File::open(cert_path)?);
                let certs =
                    rustls_pemfile::certs(&mut cert_reader).collect::<Result<Vec<_>, _>>()?;
                let mut key_reader = BufReader::new(std::fs::File::open(key_path)?);
                let key = rustls_pemfile::private_key(&mut key_reader)?
                    .ok_or_else(|| anyhow::anyhow!("no private key found"))?;
                let mut cfg = rustls::ServerConfig::builder()
                    .with_no_client_auth()
                    .with_single_cert(certs, key)?;
                cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
                cfg
            }
            _ => {
                // P0: dev self-signed certificate
                let cert_key = rcgen::generate_simple_self_signed(vec!["qianlier.local".into()])?;
                let cert_pem_str = cert_key.cert.pem();
                let key_pem_str = cert_key.key_pair.serialize_pem();

                let mut cert_reader = BufReader::new(cert_pem_str.as_bytes());
                let certs =
                    rustls_pemfile::certs(&mut cert_reader).collect::<Result<Vec<_>, _>>()?;
                let mut key_reader = BufReader::new(key_pem_str.as_bytes());
                let key = rustls_pemfile::private_key(&mut key_reader)?
                    .ok_or_else(|| anyhow::anyhow!("no private key"))?;
                let mut cfg = rustls::ServerConfig::builder()
                    .with_no_client_auth()
                    .with_single_cert(certs, key)?;
                cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
                cfg
            }
        };

        let tls_acceptor = TlsAcceptor::from(Arc::new(tls_config));

        // Create an mpsc channel for tunnel-gateway to send traffic records
        let (tunnel_tx, mut tunnel_rx) =
            tokio::sync::mpsc::unbounded_channel::<proxy::TrafficRecord>();

        let ingress = Arc::new(TransparentIngress::new(tunnel_tx));

        let acceptor = TunnelAcceptor::new(
            self.config.bind_addr,
            tls_acceptor,
            self.session_manager.clone(),
            ingress,
        );

        // Relay: tunnel records → app broadcast channel
        let traffic_tx = self.traffic_tx.clone();
        tokio::spawn(async move {
            use tracing::debug;
            while let Some(record) = tunnel_rx.recv().await {
                debug!(
                    "Tunnel record: {} {}",
                    record.request.method, record.request.path
                );
                if traffic_tx
                    .send(TrafficRecord::Proxy(Box::new(record)))
                    .is_err()
                {
                    break;
                }
            }
        });

        // Create a cancellation mechanism for the acceptor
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
                error!("Tunnel gateway server error: {}", e);
                eprintln!("Tunnel gateway server error: {e}");
            }
        });

        info!("Tunnel gateway listening on {}", self.config.bind_addr);
        Ok(true)
    }

    /// Stop the tunnel gateway.
    pub async fn stop(&self) {
        let _ = self.cancel_tx.send(true);
        info!("Tunnel gateway stopped");
    }
}
