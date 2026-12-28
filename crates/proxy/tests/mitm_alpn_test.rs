//! Client-to-proxy ALPN negotiation matrix for HTTPS MITM.
//!
//! Covers dual ALPN, h2-only, HTTP/1.1-only, no ALPN, and no common protocol.
//! Also verifies RFC 9113 §3.2: HTTP/2 over TLS is served only when ALPN
//! actually negotiated `h2`; an h2 preface on a connection that negotiated
//! HTTP/1.1 (or no ALPN) is not auto-upgraded.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Empty};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use proxy::ca::{CaAlgorithm, CertCache, RootCa};
use proxy::{
    MapRemoteRule, ProxyConfig, ProxyNotice, ProxyOptions, ProxyPolicyConfig, ProxyRuntime,
    TrafficRecord, ensure_crypto_provider,
};
use rustls::pki_types::{CertificateDer, pem::PemObject};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time::timeout;

const HOST: &str = "alpn-mitm.test";

async fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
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

async fn spawn_h2_origin() -> (SocketAddr, mpsc::Receiver<http::Version>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::channel(4);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let tx = tx.clone();
            tokio::spawn(async move {
                let service = service_fn(move |req: hyper::Request<Incoming>| {
                    let _ = tx.try_send(req.version());
                    async {
                        Ok::<_, std::convert::Infallible>(
                            http::Response::builder()
                                .header("content-type", "text/plain")
                                .body(http_body_util::Full::new(Bytes::from_static(b"ok")))
                                .unwrap(),
                        )
                    }
                });
                let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    (addr, rx)
}

async fn spawn_http1_origin() -> (SocketAddr, mpsc::Receiver<http::Version>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = mpsc::channel(4);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let tx = tx.clone();
            tokio::spawn(async move {
                let service = service_fn(move |req: hyper::Request<Incoming>| {
                    let _ = tx.try_send(req.version());
                    async {
                        Ok::<_, std::convert::Infallible>(
                            http::Response::builder()
                                .header("content-type", "text/plain")
                                .body(http_body_util::Full::new(Bytes::from_static(b"ok")))
                                .unwrap(),
                        )
                    }
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    (addr, rx)
}

struct TestProxy {
    runtime: ProxyRuntime,
    records: mpsc::UnboundedReceiver<TrafficRecord>,
    notices: mpsc::UnboundedReceiver<ProxyNotice>,
    addr: SocketAddr,
}

async fn start_proxy(ca: &RootCa, origin: Option<SocketAddr>) -> TestProxy {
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
    cert_cache.get_or_sign(HOST).unwrap();
    let policy = proxy::mitm_policy::SharedMitmPolicy::new(true, vec![HOST.into()]);
    let map_rules = origin
        .map(|addr| {
            vec![MapRemoteRule::new(
                "local origin".into(),
                format!("https://{HOST}/"),
                format!("http://{addr}/"),
            )]
        })
        .unwrap_or_default();
    let options = ProxyOptions::new(config)
        .with_storage(false)
        .with_policy(ProxyPolicyConfig {
            map_remote_rules: map_rules,
            ..Default::default()
        })
        .with_mitm_policy(policy);
    let runtime = ProxyRuntime::new(options, Some(cert_cache)).await.unwrap();
    let (records, notices) = runtime.run().await.unwrap();
    for _ in 0..50 {
        if tokio::net::TcpStream::connect(proxy_addr).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    TestProxy {
        runtime,
        records,
        notices,
        addr: proxy_addr,
    }
}

async fn open_connect(proxy_addr: SocketAddr) -> tokio::net::TcpStream {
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
    stream
}

fn client_tls_config(ca: &RootCa, alpn: &[&[u8]]) -> rustls::ClientConfig {
    let ca_cert = CertificateDer::from_pem_slice(ca.cert_pem.as_bytes()).unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(ca_cert).unwrap();
    let provider = rustls::crypto::CryptoProvider::get_default()
        .unwrap()
        .clone();
    let mut config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = alpn.iter().map(|p| p.to_vec()).collect();
    config
}

async fn tls_connect(
    proxy_addr: SocketAddr,
    ca: &RootCa,
    alpn: &[&[u8]],
) -> Result<tokio_rustls::client::TlsStream<tokio::net::TcpStream>, std::io::Error> {
    let stream = open_connect(proxy_addr).await;
    let connector = tokio_rustls::TlsConnector::from(Arc::new(client_tls_config(ca, alpn)));
    connector.connect(HOST.try_into().unwrap(), stream).await
}

async fn http1_get_over_tls(
    tls: tokio_rustls::client::TlsStream<tokio::net::TcpStream>,
) -> (http::StatusCode, String) {
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let req = http::Request::builder()
        .uri(format!("https://{HOST}/"))
        .header("host", HOST)
        .body(Empty::<Bytes>::new())
        .unwrap();
    let response = sender.send_request(req).await.unwrap();
    let status = response.status();
    let body = response.collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

async fn h2_get_over_tls(
    tls: tokio_rustls::client::TlsStream<tokio::net::TcpStream>,
) -> (http::Version, http::StatusCode, String) {
    let (mut sender, conn) =
        hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(tls))
            .await
            .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let req = http::Request::builder()
        .uri(format!("https://{HOST}/"))
        .header("host", HOST)
        .body(Empty::<Bytes>::new())
        .unwrap();
    let response = sender.send_request(req).await.unwrap();
    let version = response.version();
    let status = response.status();
    let body = response.collect().await.unwrap().to_bytes();
    (version, status, String::from_utf8_lossy(&body).into_owned())
}

async fn next_record(records: &mut mpsc::UnboundedReceiver<TrafficRecord>) -> TrafficRecord {
    timeout(Duration::from_secs(5), records.recv())
        .await
        .expect("record timed out")
        .expect("record channel closed")
}

async fn connect_pair(
    records: &mut mpsc::UnboundedReceiver<TrafficRecord>,
) -> (TrafficRecord, TrafficRecord) {
    let accepted = next_record(records).await;
    let established = next_record(records).await;
    assert_eq!(accepted.request.method, "CONNECT");
    assert_eq!(accepted.id, established.id);
    assert_eq!(accepted.response.as_ref().unwrap().status_code, 200);
    assert_eq!(established.response.as_ref().unwrap().status_code, 200);
    (accepted, established)
}

async fn expect_525(
    records: &mut mpsc::UnboundedReceiver<TrafficRecord>,
    notices: &mut mpsc::UnboundedReceiver<ProxyNotice>,
) -> TrafficRecord {
    let accepted = next_record(records).await;
    assert_eq!(accepted.request.method, "CONNECT");
    assert_eq!(accepted.response.as_ref().unwrap().status_code, 200);
    let failed = next_record(records).await;
    assert_eq!(failed.id, accepted.id);
    assert_eq!(failed.response.as_ref().unwrap().status_code, 525);
    assert_eq!(
        header(&failed, "X-Qianlier-Failure-Stage"),
        Some("client-tls")
    );
    assert!(
        timeout(Duration::from_millis(200), notices.recv())
            .await
            .is_err(),
        "protocol failure must not raise a certificate notice"
    );
    failed
}

#[tokio::test]
async fn client_alpn_matrix_and_http2_requires_negotiation() {
    ensure_crypto_provider();
    let tmp = tempfile::tempdir().unwrap();
    // SAFETY: single-threaded setup before proxy worker threads start.
    unsafe { std::env::set_var("HOME", tmp.path()) };
    let ca = RootCa::load_or_create(CaAlgorithm::EcdsaP256).unwrap();

    // ── 1. Dual ALPN selects h2 and serves HTTP/2 ──
    {
        let (origin_addr, mut origin_versions) = spawn_h2_origin().await;
        let mut proxy = start_proxy(&ca, Some(origin_addr)).await;
        let tls = tls_connect(proxy.addr, &ca, &[b"h2", b"http/1.1"])
            .await
            .expect("dual ALPN handshake");
        assert_eq!(
            tls.get_ref().1.alpn_protocol(),
            Some(b"h2".as_slice()),
            "dual ALPN must prefer h2"
        );
        let (version, status, body) = h2_get_over_tls(tls).await;
        assert_eq!(version, http::Version::HTTP_2);
        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(body, "ok");
        assert_eq!(
            timeout(Duration::from_secs(3), origin_versions.recv())
                .await
                .unwrap(),
            Some(http::Version::HTTP_2)
        );
        let (_accepted, established) = connect_pair(&mut proxy.records).await;
        assert_eq!(header(&established, "X-Qianlier-Alpn"), Some("h2"));
        assert_eq!(
            header(&established, "X-Qianlier-Alpn-Offered"),
            Some("h2,http/1.1")
        );
        let get = next_record(&mut proxy.records).await;
        assert_eq!(get.request.method, "GET");
        assert_eq!(get.metadata.http_version, "HTTP/2.0");
        proxy.runtime.shutdown();
    }

    // ── 2. Only h2 offered negotiates h2 ──
    {
        let (origin_addr, mut origin_versions) = spawn_h2_origin().await;
        let mut proxy = start_proxy(&ca, Some(origin_addr)).await;
        let tls = tls_connect(proxy.addr, &ca, &[b"h2"])
            .await
            .expect("h2-only handshake");
        assert_eq!(tls.get_ref().1.alpn_protocol(), Some(b"h2".as_slice()));
        let (version, status, body) = h2_get_over_tls(tls).await;
        assert_eq!(version, http::Version::HTTP_2);
        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(body, "ok");
        assert_eq!(
            timeout(Duration::from_secs(3), origin_versions.recv())
                .await
                .unwrap(),
            Some(http::Version::HTTP_2)
        );
        let (_accepted, established) = connect_pair(&mut proxy.records).await;
        assert_eq!(header(&established, "X-Qianlier-Alpn"), Some("h2"));
        assert_eq!(header(&established, "X-Qianlier-Alpn-Offered"), Some("h2"));
        proxy.runtime.shutdown();
    }

    // ── 3. Only HTTP/1.1 offered negotiates HTTP/1.1 and serves it ──
    {
        let (origin_addr, mut origin_versions) = spawn_http1_origin().await;
        let mut proxy = start_proxy(&ca, Some(origin_addr)).await;
        let tls = tls_connect(proxy.addr, &ca, &[b"http/1.1"])
            .await
            .expect("http/1.1-only handshake");
        assert_eq!(
            tls.get_ref().1.alpn_protocol(),
            Some(b"http/1.1".as_slice())
        );
        let (status, body) = http1_get_over_tls(tls).await;
        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(body, "ok");
        assert_eq!(
            timeout(Duration::from_secs(3), origin_versions.recv())
                .await
                .unwrap(),
            Some(http::Version::HTTP_11)
        );
        let (_accepted, established) = connect_pair(&mut proxy.records).await;
        assert_eq!(header(&established, "X-Qianlier-Alpn"), Some("http/1.1"));
        assert_eq!(
            header(&established, "X-Qianlier-Alpn-Offered"),
            Some("http/1.1")
        );
        let get = next_record(&mut proxy.records).await;
        assert_eq!(get.request.method, "GET");
        assert_eq!(get.metadata.http_version, "HTTP/1.1");
        proxy.runtime.shutdown();
    }

    // ── 4. No ALPN offered falls back to HTTP/1.1 ──
    {
        let (origin_addr, mut origin_versions) = spawn_http1_origin().await;
        let mut proxy = start_proxy(&ca, Some(origin_addr)).await;
        let tls = tls_connect(proxy.addr, &ca, &[])
            .await
            .expect("no-ALPN handshake");
        assert_eq!(tls.get_ref().1.alpn_protocol(), None);
        let (status, body) = http1_get_over_tls(tls).await;
        assert_eq!(status, http::StatusCode::OK);
        assert_eq!(body, "ok");
        assert_eq!(
            timeout(Duration::from_secs(3), origin_versions.recv())
                .await
                .unwrap(),
            Some(http::Version::HTTP_11)
        );
        let (_accepted, established) = connect_pair(&mut proxy.records).await;
        assert_eq!(header(&established, "X-Qianlier-Alpn"), Some("none"));
        assert_eq!(
            header(&established, "X-Qianlier-Alpn-Offered"),
            Some("none")
        );
        proxy.runtime.shutdown();
    }

    // ── 5. No common ALPN protocol fails the handshake cleanly ──
    {
        let (origin_addr, mut origin_versions) = spawn_h2_origin().await;
        let mut proxy = start_proxy(&ca, Some(origin_addr)).await;
        let result = tls_connect(proxy.addr, &ca, &[b"h3"]).await;
        assert!(
            result.is_err(),
            "no common ALPN must fail the TLS handshake"
        );
        let failed = expect_525(&mut proxy.records, &mut proxy.notices).await;
        assert_eq!(
            header(&failed, "X-Qianlier-Tls-Reason"),
            Some("NoApplicationProtocol")
        );
        assert_eq!(header(&failed, "X-Qianlier-Sni-Match"), Some("matched"));
        assert_eq!(header(&failed, "X-Qianlier-Alpn-Offered"), Some("h3"));
        assert!(
            timeout(Duration::from_millis(200), origin_versions.recv())
                .await
                .is_err(),
            "failed ALPN negotiation must not reach the origin"
        );
        proxy.runtime.shutdown();
    }

    // ── 6. h2 preface is rejected unless h2 was negotiated ──
    for alpn in [vec![b"http/1.1".to_vec()], Vec::new()] {
        let alpn_refs: Vec<&[u8]> = alpn.iter().map(Vec::as_slice).collect();
        let (origin_addr, mut origin_versions) = spawn_http1_origin().await;
        let mut proxy = start_proxy(&ca, Some(origin_addr)).await;
        let mut tls = tls_connect(proxy.addr, &ca, &alpn_refs)
            .await
            .expect("HTTP/1.1 fallback handshake");
        assert_ne!(tls.get_ref().1.alpn_protocol(), Some(b"h2".as_slice()));
        let preface = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\x00\x00\x00\x04\x00\x00\x00\x00\x00";
        tls.write_all(preface).await.unwrap();
        tls.flush().await.unwrap();
        let mut response = vec![0u8; 1024];
        let read = timeout(Duration::from_secs(2), tls.read(&mut response)).await;
        if let Ok(Ok(n)) = read
            && n > 0
        {
            let head = String::from_utf8_lossy(&response[..n]);
            assert!(
                !head.starts_with("PRI") && !head.contains("HTTP/2"),
                "connection without h2 ALPN must not speak HTTP/2: {head}"
            );
            assert!(
                head.starts_with("HTTP/1.1 400"),
                "HTTP/1.1 server should reject the h2 preface with 400, got: {head}"
            );
        }
        let (_accepted, _established) = connect_pair(&mut proxy.records).await;
        assert!(
            timeout(Duration::from_millis(200), proxy.records.recv())
                .await
                .is_err(),
            "rejected h2 preface must not produce a recorded HTTP request"
        );
        assert!(
            timeout(Duration::from_millis(200), origin_versions.recv())
                .await
                .is_err(),
            "rejected h2 preface must not reach the origin"
        );
        assert!(
            timeout(Duration::from_millis(200), proxy.notices.recv())
                .await
                .is_err(),
            "h2 preface rejection must not raise a certificate notice"
        );
        proxy.runtime.shutdown();
    }
}
