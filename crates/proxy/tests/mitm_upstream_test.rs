//! Failure isolation for decrypted MITM tunnels.
//!
//! Covers cross-host / nested-CONNECT / non-HTTPS rejection with 421 and zero
//! upstream, upstream TLS certificate verification failure, and HTTP-level
//! interruptions. None of these may be reported as a client certificate
//! rejection (525) or raise a certificate notice.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Empty};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use proxy::ca::{CaAlgorithm, CertCache, RootCa};
use proxy::{
    MapRemoteRule, ProxyConfig, ProxyNotice, ProxyOptions, ProxyPolicyConfig, ProxyRuntime,
    TrafficRecord, ensure_crypto_provider,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, pem::PemObject};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time::timeout;

const HOST: &str = "upstream-mitm.test";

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

/// TLS origin presenting a self-signed certificate that the platform verifier
/// does not trust. Counts every accepted TCP connection.
async fn spawn_untrusted_tls_origin() -> (SocketAddr, Arc<AtomicUsize>) {
    let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
    let mut params = rcgen::CertificateParams::new(vec!["127.0.0.1".to_string()]).unwrap();
    params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature];
    let cert = params.self_signed(&key).unwrap();
    let provider = rustls::crypto::CryptoProvider::get_default()
        .unwrap()
        .clone();
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(cert.der().to_vec())],
            PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
        )
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let attempts = Arc::new(AtomicUsize::new(0));
    let counter = attempts.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            counter.fetch_add(1, Ordering::SeqCst);
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(tls) = acceptor.accept(stream).await else {
                    return;
                };
                let service = service_fn(|_req: hyper::Request<Incoming>| async {
                    Ok::<_, std::convert::Infallible>(http::Response::new(
                        http_body_util::Full::new(Bytes::from_static(b"untrusted-origin")),
                    ))
                });
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(TokioIo::new(tls), service)
                    .await;
            });
        }
    });
    (addr, attempts)
}

/// Plain TCP origin that reads the forwarded request and closes without a
/// response, simulating an HTTP-layer interruption.
async fn spawn_closing_origin() -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let connections = Arc::new(AtomicUsize::new(0));
    let counter = connections.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            counter.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let _ = timeout(Duration::from_secs(1), stream.read(&mut buf)).await;
                drop(stream);
            });
        }
    });
    (addr, connections)
}

struct TestProxy {
    runtime: ProxyRuntime,
    records: mpsc::UnboundedReceiver<TrafficRecord>,
    notices: mpsc::UnboundedReceiver<ProxyNotice>,
    addr: SocketAddr,
}

async fn start_proxy(ca: &RootCa, target: String) -> TestProxy {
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
    let options = ProxyOptions::new(config)
        .with_storage(false)
        .with_policy(ProxyPolicyConfig {
            map_remote_rules: vec![MapRemoteRule::new(
                "test origin".into(),
                format!("https://{HOST}/"),
                target,
            )],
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

async fn open_tls(
    proxy_addr: SocketAddr,
    ca: &RootCa,
) -> tokio_rustls::client::TlsStream<tokio::net::TcpStream> {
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
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(HOST.try_into().unwrap(), stream)
        .await
        .unwrap()
}

async fn next_record(records: &mut mpsc::UnboundedReceiver<TrafficRecord>) -> TrafficRecord {
    timeout(Duration::from_secs(5), records.recv())
        .await
        .expect("record timed out")
        .expect("record channel closed")
}

async fn connect_pair(records: &mut mpsc::UnboundedReceiver<TrafficRecord>) -> TrafficRecord {
    let accepted = next_record(records).await;
    let established = next_record(records).await;
    assert_eq!(accepted.request.method, "CONNECT");
    assert_eq!(accepted.id, established.id);
    assert_eq!(accepted.response.as_ref().unwrap().status_code, 200);
    assert_eq!(established.response.as_ref().unwrap().status_code, 200);
    assert_eq!(
        established.metadata.inspection_mode,
        Some(proxy::InspectionMode::HttpsMitm)
    );
    established
}

async fn raw_http1_request(proxy_addr: SocketAddr, ca: &RootCa, request: &[u8]) -> String {
    let mut tls = open_tls(proxy_addr, ca).await;
    tls.write_all(request).await.unwrap();
    tls.flush().await.unwrap();
    let mut response = Vec::new();
    let mut buf = [0u8; 1024];
    loop {
        match timeout(Duration::from_secs(3), tls.read(&mut buf)).await {
            Ok(Ok(0)) | Err(_) => break,
            Ok(Ok(n)) => {
                response.extend_from_slice(&buf[..n]);
                if response.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            Ok(Err(_)) => break,
        }
    }
    String::from_utf8_lossy(&response).into_owned()
}

async fn http1_get_over_tls(
    proxy_addr: SocketAddr,
    ca: &RootCa,
    host: &str,
) -> (http::StatusCode, String) {
    let tls = open_tls(proxy_addr, ca).await;
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
        .await
        .unwrap();
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let req = http::Request::builder()
        .uri(format!("https://{host}/"))
        .header("host", host)
        .body(Empty::<Bytes>::new())
        .unwrap();
    let response = sender.send_request(req).await.unwrap();
    let status = response.status();
    let body = response.collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn mitm_failure_isolation_for_cross_host_upstream_tls_and_http_interruptions() {
    ensure_crypto_provider();
    let tmp = tempfile::tempdir().unwrap();
    // SAFETY: single-threaded setup before proxy worker threads start.
    unsafe { std::env::set_var("HOME", tmp.path()) };
    let ca = RootCa::load_or_create(CaAlgorithm::EcdsaP256).unwrap();

    // ── 1. Cross-host Host header, nested CONNECT and non-HTTPS scheme get
    // 421 before recording or forwarding ──
    {
        let (origin_addr, mut origin_versions) = spawn_http1_origin().await;
        let mut proxy = start_proxy(&ca, format!("http://{origin_addr}/")).await;
        let requests: [&[u8]; 3] = [
            b"GET / HTTP/1.1\r\nHost: other.test\r\nConnection: close\r\n\r\n",
            b"CONNECT other.test:443 HTTP/1.1\r\nHost: other.test:443\r\nConnection: close\r\n\r\n",
            b"GET http://upstream-mitm.test/ HTTP/1.1\r\nHost: upstream-mitm.test\r\nConnection: close\r\n\r\n",
        ];
        for request in requests {
            let response = raw_http1_request(proxy.addr, &ca, request).await;
            assert!(
                response.starts_with("HTTP/1.1 421"),
                "expected 421 for {:?}, got {response:?}",
                String::from_utf8_lossy(request)
            );
            let _established = connect_pair(&mut proxy.records).await;
            assert!(
                timeout(Duration::from_millis(150), proxy.records.recv())
                    .await
                    .is_err(),
                "421 must not record an inner request"
            );
            assert!(
                timeout(Duration::from_millis(150), origin_versions.recv())
                    .await
                    .is_err(),
                "421 must not reach the origin"
            );
            assert!(
                timeout(Duration::from_millis(150), proxy.notices.recv())
                    .await
                    .is_err()
            );
        }
        proxy.runtime.shutdown();
    }

    // ── 2. Upstream untrusted TLS certificate fails on the inner request,
    // never as a client 525 / certificate notice ──
    {
        let (origin_addr, attempts) = spawn_untrusted_tls_origin().await;
        let mut proxy = start_proxy(&ca, format!("https://{origin_addr}/")).await;
        let (status, _body) = http1_get_over_tls(proxy.addr, &ca, HOST).await;
        assert_eq!(
            status,
            http::StatusCode::BAD_GATEWAY,
            "upstream TLS failure must surface as an upstream error response"
        );
        let established = connect_pair(&mut proxy.records).await;
        assert_eq!(
            established.response.as_ref().unwrap().status_code,
            200,
            "client TLS succeeded; CONNECT must stay decrypted 200"
        );
        let inner = next_record(&mut proxy.records).await;
        assert_eq!(inner.request.method, "GET");
        assert_ne!(inner.id, established.id);
        assert_eq!(
            inner.metadata.connection_id.as_deref(),
            Some(established.id.as_str())
        );
        let response = inner.response.as_ref().expect("synthetic error response");
        assert_eq!(response.status_code, 502);
        assert!(
            inner.metadata.tags.iter().any(|tag| tag == "error"),
            "upstream TLS failure must tag the inner record as an error"
        );
        assert!(
            header(&inner, "X-Qianlier-Failure-Stage").is_none(),
            "upstream failure must not be labelled as a client TLS failure"
        );
        assert!(
            timeout(Duration::from_millis(200), proxy.notices.recv())
                .await
                .is_err(),
            "upstream TLS failure must not raise a client certificate notice"
        );
        assert!(
            attempts.load(Ordering::SeqCst) >= 1,
            "the proxy must actually attempt the upstream TLS connection"
        );
        proxy.runtime.shutdown();
    }

    // ── 3. HTTP-layer interruption (origin closes without a response) ──
    {
        let (origin_addr, connections) = spawn_closing_origin().await;
        let mut proxy = start_proxy(&ca, format!("http://{origin_addr}/")).await;
        let (status, _body) = http1_get_over_tls(proxy.addr, &ca, HOST).await;
        assert_eq!(status, http::StatusCode::BAD_GATEWAY);
        let established = connect_pair(&mut proxy.records).await;
        assert_eq!(established.response.as_ref().unwrap().status_code, 200);
        let inner = next_record(&mut proxy.records).await;
        assert_eq!(inner.request.method, "GET");
        assert_eq!(inner.response.as_ref().unwrap().status_code, 502);
        assert!(inner.metadata.tags.iter().any(|tag| tag == "error"));
        assert!(
            timeout(Duration::from_millis(200), proxy.notices.recv())
                .await
                .is_err(),
            "HTTP-layer interruption must not raise a certificate notice"
        );
        assert!(connections.load(Ordering::SeqCst) >= 1);
        proxy.runtime.shutdown();
    }

    // ── 4. Client closes after a successful handshake without a request ──
    {
        let (origin_addr, mut origin_versions) = spawn_http1_origin().await;
        let mut proxy = start_proxy(&ca, format!("http://{origin_addr}/")).await;
        let tls = open_tls(proxy.addr, &ca).await;
        let _established = connect_pair(&mut proxy.records).await;
        drop(tls);
        assert!(
            timeout(Duration::from_millis(250), proxy.records.recv())
                .await
                .is_err(),
            "closing after handshake must not emit an inner record"
        );
        assert!(
            timeout(Duration::from_millis(150), proxy.notices.recv())
                .await
                .is_err(),
            "closing after handshake must not raise a certificate notice"
        );
        assert!(
            timeout(Duration::from_millis(150), origin_versions.recv())
                .await
                .is_err()
        );
        proxy.runtime.shutdown();
    }
}
