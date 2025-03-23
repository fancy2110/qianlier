use anyhow::{bail, Context, Result};
use proto::{
    congestion, crypto::rustls::QuicServerConfig, IdleTimeout, ServerConfig, TransportConfig,
    VarInt,
};
use rustls::{
    crypto::ring::cipher_suite,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};
use rustls_pemfile::Item;
use std::{
    fs::{self, File},
    io::BufReader,
    net::{IpAddr, SocketAddr},
    ops::Deref,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tracing::{debug, info, warn};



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
    pub(crate) cert_path: PathBuf,
    pub(crate) key_path: PathBuf,
    pub(crate) password: Option<String>,

    /// for TunnelOut only
    pub default_tcp_upstream: Option<SocketAddr>,
    pub default_udp_upstream: Option<SocketAddr>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            addr: IpAddr::V4(std::net::Ipv4Addr::new(127, 0, 0, 1)),
            port: 0,
            mode: ServiceMode::Tcp,
            workers: 0,
            quic_timeout_ms: 0,
            tcp_timeout_ms: 0,
            udp_timeout_ms: 0,
            cert_path: Default::default(),
            key_path: Default::default(),
            password: Default::default(),
            default_tcp_upstream: Default::default(),
            default_udp_upstream: Default::default(),
        }
    }
}

impl Config {
    pub fn new(
        addr: IpAddr,
        port: u16,
        cert_path: PathBuf,
        key_path: PathBuf,
        mode: ServiceMode,
    ) -> Self {
        Self {
            addr,
            port,
            mode,
            workers: 0,
            cert_path,
            key_path,
            password: None,
            quic_timeout_ms: 1000,
            tcp_timeout_ms: 1000,
            udp_timeout_ms: 1000,
            default_tcp_upstream: None,
            default_udp_upstream: None,
        }
    }

    pub(crate) fn load_socket_addr(&self) -> std::net::SocketAddr {
        SocketAddr::new(self.addr, self.port)
    }

    /// load cert config
    fn load_cert_config(&self) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
        info!(
            "load quic server cert file,{:?}, {:?}",
            self.cert_path, self.key_path
        );

        let cert_path = self.cert_path.as_path();
        let key_path = self.key_path.as_path();

        let (certs, key) = if cert_path.is_file() {
            info!("will use auto-generated self-signed certificate.");
            warn!("============================= WARNING ==============================");
            warn!("No valid certificate path is provided, a self-signed certificate");
            warn!("for the domain \"localhost\" is generated.");
            warn!("============== Be cautious, this is for TEST only!!! ===============");
            let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
            let key = PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der());
            let cert = CertificateDer::from(cert.cert);
            (vec![cert], PrivateKeyDer::Pkcs8(key))
        } else {
            let certs = Self::load_certificates_from_pem(cert_path)
                .context(format!("failed to read cert file: {:?}", cert_path))?;
            let key = Self::load_private_key_from_pem(key_path)
                .context(format!("failed to read key file: {:?}", key_path))?;
            (certs, key)
        };

        Ok((certs, key))
    }

    pub(crate) fn load_quic_server_config(&self) -> Result<ServerConfig> {
        let (certs, key) = self
            .load_cert_config()
            .context("failed to load cert config")?;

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

    pub fn load_certificates_from_pem(path: &Path) -> Result<Vec<CertificateDer<'static>>> {
        let cert_buf = fs::read(path).context("reading cert failed")?;
        let cert_buf = &mut cert_buf.as_ref();
        let certs = rustls_pemfile::certs(cert_buf);
        Ok(certs.filter_map(Result::ok).collect())
    }

    pub fn load_private_key_from_pem(path: &Path) -> Result<PrivateKeyDer<'static>> {
        let file = File::open(path)?;
        let mut reader = BufReader::new(&file);

        let key =
            match rustls_pemfile::read_one(&mut reader).context("failed to read private key")? {
                Some(Item::Pkcs1Key(key)) => PrivateKeyDer::Pkcs1(key),
                Some(Item::Pkcs8Key(key)) => PrivateKeyDer::Pkcs8(key),
                Some(Item::Sec1Key(key)) => PrivateKeyDer::Sec1(key),
                _ => bail!("unexpected private key"),
            };

        Ok(key)
    }
}
