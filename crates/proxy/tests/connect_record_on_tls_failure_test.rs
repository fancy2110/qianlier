//! Regression test for the core capture contract.
//!
//! When a client sends `CONNECT host:443` but aborts the MITM TLS handshake
//! because it does not trust Qianlier's root CA (the common case before the
//! CA is installed), the tunnel must still surface as a session row carrying
//! at least the host. Previously the CONNECT record was emitted only *after*
//! a successful TLS accept, so a trust rejection produced `proxy.request
//! .received method=CONNECT` in the logs but no record reached the UI.
//!
//! This test drives a CONNECT to a MITM-enabled proxy with a client that
//! offers an *empty* root store, so the handshake always fails, and asserts a
//! CONNECT record carrying the host is nonetheless emitted.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use proxy::ca::{CaAlgorithm, CertCache, RootCa};
use proxy::{ProxyConfig, ProxyOptions, ProxyRuntime, ensure_crypto_provider};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::time::timeout;

const HOST: &str = "tls-fail.test";

async fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// CONNECT, then perform a TLS handshake the proxy cannot satisfy because the
/// client trusts no root CA. Returns the raw rustls/IO error (expected).
async fn connect_with_untrusted_client(proxy_addr: SocketAddr) {
    let mut stream = tokio::net::TcpStream::connect(proxy_addr).await.unwrap();
    stream
        .write_all(format!("CONNECT {HOST}:443 HTTP/1.1\r\nHost: {HOST}:443\r\n\r\n").as_bytes())
        .await
        .unwrap();

    let mut buf = vec![0u8; 1024];
    let mut header = String::new();
    loop {
        let n = stream.read(&mut buf).await.unwrap();
        header.push_str(&String::from_utf8_lossy(&buf[..n]));
        if header.contains("\r\n\r\n") {
            break;
        }
    }
    assert!(header.starts_with("HTTP/1.1 200"), "CONNECT: {header}");

    // Empty root store: the proxy's leaf cert (signed by our CA) can never be
    // validated, so the client must abort with a trust error.
    let provider = rustls::crypto::CryptoProvider::get_default()
        .unwrap()
        .clone();
    let client_config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(client_config));
    let result = connector.connect(HOST.try_into().unwrap(), stream).await;
    assert!(result.is_err(), "TLS handshake must fail without the CA");
}

#[tokio::test]
async fn connect_record_is_emitted_even_when_tls_fails() {
    ensure_crypto_provider();

    let tmp = tempfile::tempdir().unwrap();
    // SAFETY: single-threaded setup before proxy worker threads start.
    unsafe { std::env::set_var("HOME", tmp.path()) };
    let ca = RootCa::load_or_create(CaAlgorithm::EcdsaP256).unwrap();

    let proxy_port = free_port().await;
    let proxy_addr: SocketAddr = ([127, 0, 0, 1], proxy_port).into();
    let config = ProxyConfig::builder()
        .listen_sockets(vec![proxy_addr])
        .http_port(proxy_port)
        .disable_https_port()
        .capture_body(true)
        .max_clients(32)
        .build();

    let cert_cache = Arc::new(CertCache::new(ca.clone(), 64));
    let policy = proxy::mitm_policy::SharedMitmPolicy::new(true, vec![HOST.into()]);
    let options = ProxyOptions::new(config)
        .with_storage(false)
        .with_mitm_policy(policy);
    let runtime = ProxyRuntime::new(options, Some(cert_cache)).await.unwrap();
    let (mut records, _notices) = runtime.run().await.unwrap();

    for _ in 0..50 {
        if tokio::net::TcpStream::connect(proxy_addr).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    timeout(
        Duration::from_secs(10),
        connect_with_untrusted_client(proxy_addr),
    )
    .await
    .expect("CONNECT + failed TLS must not time out");

    // Wait for the tunnel record(s). The core contract: at least one CONNECT
    // row carrying the host reaches the UI even though TLS never succeeded.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut found = false;
    while tokio::time::Instant::now() < deadline {
        if let Ok(Some(record)) = timeout(Duration::from_millis(500), records.recv()).await {
            if record.request.method == "CONNECT" && record.request.host.as_deref() == Some(HOST) {
                found = true;
                break;
            }
        } else {
            break;
        }
    }
    assert!(
        found,
        "expected a CONNECT session record carrying {HOST} despite the TLS failure"
    );

    runtime.shutdown();
}
