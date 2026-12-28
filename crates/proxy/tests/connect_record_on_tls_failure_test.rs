//! Regression tests for the CONNECT client-TLS failure contract.
//!
//! When a client sends `CONNECT host:port` but the MITM TLS handshake fails
//! (untrusted root, abrupt disconnect, non-TLS bytes), the proxy must update
//! the *same* CONNECT record id from Accepted (200) to the local 525
//! diagnostic, carry the failure-stage/reason headers, never contact the
//! upstream, and only raise a certificate notice for real certificate
//! rejections.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use proxy::ca::{CaAlgorithm, CertCache, RootCa};
use proxy::{
    ProxyConfig, ProxyNotice, ProxyOptions, ProxyRuntime, TrafficRecord, ensure_crypto_provider,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::time::timeout;

const HOST: &str = "localhost";

async fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn read_connect_response(stream: &mut tokio::net::TcpStream) -> String {
    let mut buf = vec![0u8; 1024];
    let mut header = String::new();
    loop {
        let n = stream.read(&mut buf).await.unwrap();
        if n == 0 {
            break;
        }
        header.push_str(&String::from_utf8_lossy(&buf[..n]));
        if header.contains("\r\n\r\n") {
            break;
        }
    }
    header
}

async fn open_connect(
    proxy_addr: SocketAddr,
    upstream_port: u16,
) -> (tokio::net::TcpStream, SocketAddr) {
    let mut stream = tokio::net::TcpStream::connect(proxy_addr).await.unwrap();
    let client_addr = stream.local_addr().unwrap();
    stream
        .write_all(
            format!(
                "CONNECT {HOST}:{upstream_port} HTTP/1.1\r\nHost: {HOST}:{upstream_port}\r\n\r\n"
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let header = read_connect_response(&mut stream).await;
    assert!(header.starts_with("HTTP/1.1 200"), "CONNECT: {header}");
    (stream, client_addr)
}

fn header<'a>(record: &'a TrafficRecord, name: &str) -> Option<&'a str> {
    record
        .response
        .as_ref()?
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .and_then(|(_, values)| values.first())
        .map(String::as_str)
}

async fn next_record(
    records: &mut tokio::sync::mpsc::UnboundedReceiver<TrafficRecord>,
) -> TrafficRecord {
    timeout(Duration::from_secs(5), records.recv())
        .await
        .expect("traffic record timed out")
        .expect("traffic channel closed")
}

/// Collect the Accepted + terminal 525 pair for one CONNECT and assert they
/// share the same record id.
async fn wait_for_connect_terminal(
    records: &mut tokio::sync::mpsc::UnboundedReceiver<TrafficRecord>,
) -> (TrafficRecord, TrafficRecord) {
    let accepted = next_record(records).await;
    assert_eq!(accepted.request.method, "CONNECT");
    assert_eq!(accepted.request.host.as_deref(), Some(HOST));
    assert_eq!(
        accepted.response.as_ref().unwrap().status_code,
        200,
        "the opening CONNECT record must be Accepted 200"
    );
    assert_eq!(
        header(&accepted, "X-Qianlier-Tunnel"),
        Some("CONNECT established; negotiating TLS")
    );
    assert!(header(&accepted, "X-Qianlier-Failure-Stage").is_none());
    assert_eq!(header(&accepted, "X-Qianlier-Sni-Match"), Some("matched"));

    let terminal = next_record(records).await;
    assert_eq!(
        terminal.id, accepted.id,
        "failure must replace the opening CONNECT row, not create a duplicate"
    );
    assert_eq!(terminal.request.method, "CONNECT");
    assert_eq!(terminal.request.host.as_deref(), Some(HOST));
    assert_eq!(
        terminal.metadata.connection_id.as_deref(),
        Some(accepted.id.as_str())
    );
    assert_eq!(
        terminal.response.as_ref().unwrap().status_code,
        525,
        "TLS failure must be a local 525 diagnostic"
    );
    assert_eq!(
        header(&terminal, "X-Qianlier-Failure-Stage"),
        Some("client-tls")
    );
    assert_eq!(terminal.metadata.inspection_mode, None);
    assert!(terminal.metadata.tls_enabled);
    let network = terminal
        .timing
        .network
        .as_deref()
        .expect("client TLS timing must be recorded");
    assert!(network.client_tls.is_some());
    assert_eq!(network.failure, Some(proxy::timing::Failure::ClientTls));
    (accepted, terminal)
}

async fn assert_no_more_records(records: &mut tokio::sync::mpsc::UnboundedReceiver<TrafficRecord>) {
    assert!(
        timeout(Duration::from_millis(150), records.recv())
            .await
            .is_err(),
        "unexpected extra traffic record"
    );
}

#[tokio::test]
async fn connect_tls_failures_keep_one_id_and_only_notice_certificate_rejections() {
    ensure_crypto_provider();

    let tmp = tempfile::tempdir().unwrap();
    // SAFETY: single-threaded setup before proxy worker threads start.
    unsafe { std::env::set_var("HOME", tmp.path()) };
    let ca = RootCa::load_or_create(CaAlgorithm::EcdsaP256).unwrap();

    // Local upstream that must never receive a connection: the client TLS
    // handshake fails before any request could be forwarded.
    let upstream_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_port = upstream_listener.local_addr().unwrap().port();
    let upstream_connections = Arc::new(AtomicUsize::new(0));
    let accept_counter = upstream_connections.clone();
    let upstream_task = tokio::spawn(async move {
        while let Ok((_stream, _)) = upstream_listener.accept().await {
            accept_counter.fetch_add(1, Ordering::SeqCst);
        }
    });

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
    let (mut records, mut notices) = runtime.run().await.unwrap();

    for _ in 0..50 {
        if tokio::net::TcpStream::connect(proxy_addr).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // ── Scenario 1: client trusts no root CA and rejects the leaf cert ──
    let (stream, client_addr) = open_connect(proxy_addr, upstream_port).await;
    let provider = rustls::crypto::CryptoProvider::get_default()
        .unwrap()
        .clone();
    let client_config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(client_config));
    let result = connector.connect(HOST.try_into().unwrap(), stream).await;
    assert!(result.is_err(), "TLS handshake must fail without the CA");

    let (accepted, failed) = timeout(
        Duration::from_secs(5),
        wait_for_connect_terminal(&mut records),
    )
    .await
    .expect("CONNECT + failed TLS must not time out");
    let authority = format!("https://{HOST}:{upstream_port}");
    assert_eq!(accepted.request.uri, authority);
    assert_eq!(failed.request.uri, authority);
    let tls_error = header(&failed, "X-Qianlier-Tls-Error").expect("TLS error header");
    assert!(!tls_error.is_empty());
    assert_eq!(header(&failed, "X-Qianlier-Tls-Reason"), Some("UnknownCA"));
    assert_eq!(header(&failed, "X-Qianlier-Sni-Match"), Some("matched"));
    assert_eq!(header(&failed, "X-Qianlier-Alpn-Offered"), Some("none"));

    let notice = timeout(Duration::from_secs(2), notices.recv())
        .await
        .expect("certificate rejection notice timed out")
        .expect("notice channel closed");
    match notice {
        ProxyNotice::ClientCertificateUntrusted {
            host,
            client,
            reason,
        } => {
            assert_eq!(host, HOST);
            assert_eq!(client, client_addr.to_string());
            assert_eq!(reason, "UnknownCA");
        }
    }
    assert!(notices.try_recv().is_err(), "expected exactly one notice");
    assert_no_more_records(&mut records).await;
    assert_eq!(
        upstream_connections.load(Ordering::SeqCst),
        0,
        "failed client TLS must never contact the upstream"
    );

    // ── Scenario 2: matching ClientHello, then the client disconnects
    // before completing the TLS handshake ──
    let (mut stream, _) = open_connect(proxy_addr, upstream_port).await;
    let mut hello_config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();
    hello_config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    let mut client_conn =
        rustls::ClientConnection::new(Arc::new(hello_config), HOST.try_into().unwrap()).unwrap();
    let mut hello_bytes = Vec::new();
    while client_conn.wants_write() {
        client_conn.write_tls(&mut hello_bytes).unwrap();
    }
    assert!(!hello_bytes.is_empty(), "client must produce a ClientHello");
    stream.write_all(&hello_bytes).await.unwrap();
    stream.flush().await.unwrap();
    drop(stream);

    let (accepted, failed) = timeout(
        Duration::from_secs(5),
        wait_for_connect_terminal(&mut records),
    )
    .await
    .expect("EOF failure record timed out");
    assert_eq!(
        header(&accepted, "X-Qianlier-Alpn-Offered"),
        Some("h2,http/1.1"),
        "offered ALPN must be captured from the ClientHello"
    );
    let reason = header(&failed, "X-Qianlier-Tls-Reason").expect("reason header");
    assert!(
        matches!(reason, "UnexpectedEof" | "PeerReset" | "Timeout" | "Other"),
        "abrupt disconnect must not be classified as certificate rejection, got {reason}"
    );
    assert_eq!(header(&failed, "X-Qianlier-Sni-Match"), Some("matched"));
    assert_eq!(
        header(&failed, "X-Qianlier-Alpn-Offered"),
        Some("h2,http/1.1")
    );
    assert!(
        timeout(Duration::from_millis(200), notices.recv())
            .await
            .is_err(),
        "abrupt disconnect must not raise a certificate notice"
    );
    assert_no_more_records(&mut records).await;
    assert_eq!(upstream_connections.load(Ordering::SeqCst), 0);

    // ── Scenario 3: plaintext bytes instead of TLS stay opaque ──
    let (mut stream, _) = open_connect(proxy_addr, upstream_port).await;
    stream
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .await
        .unwrap();
    let passthrough = next_record(&mut records).await;
    assert_eq!(passthrough.request.method, "CONNECT");
    assert_eq!(
        passthrough.response.as_ref().unwrap().status_code,
        200,
        "non-TLS input must fall back to an opaque relay, not a TLS failure"
    );
    assert_eq!(
        header(&passthrough, "X-Qianlier-Tunnel"),
        Some("Tunnel relayed without decryption")
    );
    assert_eq!(
        header(&passthrough, "X-Qianlier-Failure-Stage"),
        Some("sni-check")
    );
    assert_eq!(
        header(&passthrough, "X-Qianlier-Sni-Match"),
        Some("invalid")
    );
    assert_eq!(
        passthrough.metadata.inspection_mode,
        Some(proxy::InspectionMode::TlsPassthrough)
    );
    assert!(
        timeout(Duration::from_millis(200), notices.recv())
            .await
            .is_err(),
        "non-TLS input must not raise a certificate notice"
    );
    drop(stream);
    // The opaque relay dials the upstream as designed.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while upstream_connections.load(Ordering::SeqCst) == 0 && tokio::time::Instant::now() < deadline
    {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(upstream_connections.load(Ordering::SeqCst), 1);

    upstream_task.abort();
    runtime.shutdown();
}
