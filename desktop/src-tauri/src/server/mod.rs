use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{bail, Context, Result};
use config::{Config, SUPPORTED_CIPHER_SUITES};
use proto::{
    congestion, crypto::rustls::QuicServerConfig, IdleTimeout, ServerConfig, TransportConfig,
    VarInt,
};
use quinn::Endpoint;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tracing::{debug, error, info};

use crate::{connection::TunnelType, tunnel::TunnelMessage};

mod authenticate;
pub mod config;
pub mod event;

pub enum State {
    Stopped,
    Running,
}

/**
 * core server
 *
 */
pub struct Server {
    state: Arc<Mutex<State>>,
    config: Config,
    endpoint: Option<Endpoint>,
}

impl Server {
    /**
     * create a new server instance with given config
     */
    pub fn new(config: Config) -> Self {
        Self {
            state: Arc::new(Mutex::new(State::Stopped)),
            config,
            endpoint: None,
        }
    }

    /// bind the server to the given address
    fn bind(&mut self) -> Result<bool> {
        let mut state = self.state.lock().unwrap();
        *state = State::Running;

        let addr: SocketAddr = self.config.load_socket_addr();
        let quinn_server_cfg = self.config.load_quic_server_config()?;
        let endpoint = Endpoint::server(quinn_server_cfg, addr)?;
        info!(
            "tunnel server is bound on address: {}, idle_timeout: {}",
            endpoint.local_addr()?,
            self.config.quic_timeout_ms
        );
        self.endpoint = Some(endpoint);
        Ok(true)
    }

    /// serve the server
    async fn serve(&mut self) -> Result<()> {
        debug!("serve the server");
        let endpoint = self.endpoint.take().context("failed")?;

        while let Some(client_conn) = endpoint.accept().await {
            let config = self.config.clone();
            debug!("accept a new connection, {}", client_conn.remote_address());
            tokio::spawn(async move {
                let client_conn = client_conn.await?;
                let tun_type = Self::authenticate_connection(&config, client_conn).await?;

                match tun_type {
                    TunnelType::TcpOut(info) => {
                        info.process(config.tcp_timeout_ms).await;
                    }
                    TunnelType::TcpIn(mut info) => {
                        info.start(false, &mut None, config.tcp_timeout_ms).await;
                        info.tcp_server.shutdown().await.ok();
                    }
                    TunnelType::UdpOut(info) => {
                        info.process(config.tcp_timeout_ms).await;
                    }
                    TunnelType::UdpIn(mut info) => {
                        info.start(None, false, config.udp_timeout_ms).await.ok();
                    }
                }

                Ok::<(), anyhow::Error>(())
            });
        }

        info!("server is stopped");
        Ok(())
    }

    /**
     * start the server
     */
    pub fn start(&mut self) -> Result<bool> {
        let workers = if self.config.workers > 0 {
            self.config.workers
        } else {
            match std::thread::available_parallelism() {
                Ok(parallelism) => parallelism.get(),
                Err(_) => 1,
            }
        };
        debug!("start server with workers: {}", workers);

        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(workers)
            .build()
            .unwrap()
            .block_on(async {
                match self.bind() {
                    Ok(_) => self.serve().await,
                    Err(_err) => {
                        error!("{}", _err);
                        Err(_err)
                    }
                }
            })?;
        info!("server is stopped");
        Ok(true)
    }

    pub fn stop(&mut self) {}
}
