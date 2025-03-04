use anyhow::{Context, Result};
use proto::{
    congestion, crypto::rustls::QuicServerConfig, IdleTimeout, ServerConfig, TransportConfig,
    VarInt,
};
use rustls::{
    crypto::ring::cipher_suite,
    pki_types::{CertificateDer, PrivateKeyDer},
};
use std::{
    net::{IpAddr, SocketAddr},
    ops::Deref,
    sync::Arc,
    time::Duration,
};
use tracing::{debug, info};

pub const SUPPORTED_CIPHER_SUITE_STRS: &[&str] = &[
    "chacha20-poly1305",
    "aes-256-gcm",
    "aes-128-gcm",
    // the following ciphers don't work at the moement, will look into it later
    // "ecdhe-ecdsa-aes256-gcm",
    // "ecdhe-ecdsa-aes128-gcm",
    // "ecdhe-ecdsa-chacha20-poly1305",
    // "ecdhe-rsa-aes256-gcm",
    // "ecdhe-rsa-aes128-gcm",
    // "ecdhe-rsa-chacha20-poly1305",
];

pub static SUPPORTED_CIPHER_SUITES: &[rustls::SupportedCipherSuite] = &[
    cipher_suite::TLS13_CHACHA20_POLY1305_SHA256,
    cipher_suite::TLS13_AES_256_GCM_SHA384,
    cipher_suite::TLS13_AES_128_GCM_SHA256,
];
pub(crate) struct SelectedCipherSuite(rustls::SupportedCipherSuite);

impl std::str::FromStr for SelectedCipherSuite {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "chacha20-poly1305" => Ok(SelectedCipherSuite(
                cipher_suite::TLS13_CHACHA20_POLY1305_SHA256,
            )),
            "aes-256-gcm" => Ok(SelectedCipherSuite(cipher_suite::TLS13_AES_256_GCM_SHA384)),
            "aes-128-gcm" => Ok(SelectedCipherSuite(cipher_suite::TLS13_AES_128_GCM_SHA256)),
            // "ecdhe-ecdsa-aes256-gcm" => Ok(SelectedCipherSuite(
            //     rustls::cipher_suite::TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,
            // )),
            // "ecdhe-ecdsa-aes128-gcm" => Ok(SelectedCipherSuite(
            //     rustls::cipher_suite::TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
            // )),
            // "ecdhe-ecdsa-chacha20-poly1305" => Ok(SelectedCipherSuite(
            //     rustls::cipher_suite::TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256,
            // )),
            // "ecdhe-rsa-aes256-gcm" => Ok(SelectedCipherSuite(
            //     rustls::cipher_suite::TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,
            // )),
            // "ecdhe-rsa-aes128-gcm" => Ok(SelectedCipherSuite(
            //     rustls::cipher_suite::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
            // )),
            // "ecdhe-rsa-chacha20-poly1305" => Ok(SelectedCipherSuite(
            //     rustls::cipher_suite::TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256,
            // )),
            _ => Ok(SelectedCipherSuite(
                cipher_suite::TLS13_CHACHA20_POLY1305_SHA256,
            )),
        }
    }
}

impl Deref for SelectedCipherSuite {
    type Target = rustls::SupportedCipherSuite;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Debug, Clone)]
pub enum ServiceMode {
    Tcp,
    Udp,
}

/**
 * Server config
 */
#[derive(Debug, Clone)]
pub struct Config {
    pub addr: IpAddr,
    pub port: u16,
    pub mode: ServiceMode,
    pub workers: usize,
    pub(crate) quic_timeout_ms: u64,
    pub(crate) tcp_timeout_ms: u64,
    pub(crate) udp_timeout_ms: u64,
    pub(crate) cert_path: Option<String>,
    pub(crate) key_path: Option<String>,
    pub(crate) password: Option<String>,

    /// for TunnelOut only
    pub default_tcp_upstream: Option<SocketAddr>,
    pub default_udp_upstream: Option<SocketAddr>,
}

impl Config {
    pub fn new(addr: IpAddr, port: u16, mode: ServiceMode) -> Self {
        Self {
            addr,
            port,
            mode,
            workers: 0,
            cert_path: None,
            key_path: None,
            password: None,
            quic_timeout_ms: 1000,
            tcp_timeout_ms: 1000,
            udp_timeout_ms: 1000,
            default_tcp_upstream: None,
            default_udp_upstream: None,
        }
    }

    pub(crate) fn fetch_cert_path(&self) -> Result<(&str, &str)> {
        let cert_path = match &self.cert_path {
            Some(path) => path.as_str(),
            None => panic!("cert path is not set"),
        };

        let key_path = match &self.key_path {
            Some(path) => path.as_str(),
            None => panic!("key path is not set"),
        };
        Ok((cert_path, key_path))
    }

    pub(crate) fn load_socket_addr(&self) -> std::net::SocketAddr {
        SocketAddr::new(self.addr, self.port)
    }

    /// load cert config
    fn load_cert_config(
        cert_path: &str,
        key_path: &str,
    ) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
        panic!("not implemented")
    }

    pub(crate) fn load_quic_server_config(&self) -> Result<ServerConfig> {
        let (cert_path, key_path) = self.fetch_cert_path()?;
        info!("load quic server cert file,{}, {}", cert_path, key_path);

        let (certs, key) =
            Self::load_cert_config(cert_path, key_path).context("failed to load cert config")?;

        let default_provider = rustls::crypto::ring::default_provider();
        let provider = rustls::crypto::CryptoProvider {
            cipher_suites: SUPPORTED_CIPHER_SUITES.into(),
            ..default_provider
        };

        let tls_server_cfg = rustls::ServerConfig::builder_with_provider(provider.into())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(certs, key)
            .unwrap();

        let mut transport_cfg = TransportConfig::default();
        transport_cfg.stream_receive_window(VarInt::from_u32(1024 * 1024));
        transport_cfg.receive_window(VarInt::from_u32(1024 * 1024 * 2));
        transport_cfg.send_window(1024 * 1024 * 2);
        transport_cfg.congestion_controller_factory(Arc::new(congestion::BbrConfig::default()));
        let quic_timeout_ms = self.quic_timeout_ms;
        if quic_timeout_ms > 0 {
            let idle_timeout = VarInt::from_u64(quic_timeout_ms).unwrap_or(VarInt::MAX);
            let timeout = IdleTimeout::from(idle_timeout);
            transport_cfg.max_idle_timeout(Some(timeout));
            transport_cfg.keep_alive_interval(Some(Duration::from_millis(quic_timeout_ms * 2 / 3)));
        }
        transport_cfg.max_concurrent_bidi_streams(VarInt::from_u32(1024));

        let quic_server_cfg = Arc::new(QuicServerConfig::try_from(tls_server_cfg)?);
        let mut quinn_server_cfg = ServerConfig::with_crypto(quic_server_cfg);
        quinn_server_cfg.transport = Arc::new(transport_cfg);

        debug!("load quic server config");
        Ok(quinn_server_cfg)
    }
}
