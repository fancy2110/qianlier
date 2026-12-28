//! Regression test for HTTPS MITM over HTTP/2.
//!
//! The MITM TLS acceptor used to advertise only `http/1.1` in ALPN and serve
//! the decrypted stream with an HTTP/1-only hyper connection. Browsers quietly
//! downgraded to HTTP/1.1, but strict HTTP/2 clients (gRPC, Go's http2
//! transport, many native apps) aborted the TLS handshake, so those sessions
//! could never be intercepted. This test drives a real CONNECT tunnel with a
//! client that offers *only* `h2` and asserts the handshake negotiates h2 and
//! the proxy answers real concurrent HTTP/2 requests instead of failing the
//! tunnel, preserving distinct request ids under the shared CONNECT id.

use std::collections::HashMap;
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
    BodyContent, MapRemoteRule, ProxyConfig, ProxyOptions, ProxyPolicyConfig, ProxyRuntime,
    ensure_crypto_provider,
};
use rustls::pki_types::{CertificateDer, pem::PemObject};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time::timeout;

const HOST: &str = "h2-mitm.test";

async fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// The forwarder preserves HTTP/2. Serve h2c on loopback so only the
/// client-to-proxy TLS leg needs a certificate and a private trust store.
async fn spawn_origin() -> (SocketAddr, mpsc::Receiver<http::request::Parts>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, received) = mpsc::channel(4);
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let service = service_fn(move |req: hyper::Request<Incoming>| {
            let (parts, _body) = req.into_parts();
            let path = parts.uri.path().to_string();
            tx.try_send(parts).unwrap();
            async move {
                let body: &'static str = match path.as_str() {
                    "/one" => "one-body",
                    "/two" => "two-body",
                    _ => "h2-body",
                };
                Ok::<_, std::convert::Infallible>(
                    http::Response::builder()
                        .header("content-type", "text/plain")
                        .body(http_body_util::Full::new(Bytes::from_static(
                            body.as_bytes(),
                        )))
                        .unwrap(),
                )
            }
        });
        hyper::server::conn::http2::Builder::new(TokioExecutor::new())
            .serve_connection(TokioIo::new(stream), service)
            .await
            .unwrap();
    });
    (addr, received)
}

/// CONNECT to `host:443`, then speak h2 over the tunnel with an ALPN list of
/// only `h2`. Returns the negotiated ALPN and both response status/body pairs.
async fn h2_via_connect(
    proxy_addr: SocketAddr,
    ca: &RootCa,
) -> Result<
    (
        Option<Vec<u8>>,
        (http::StatusCode, Bytes),
        (http::StatusCode, Bytes),
    ),
    Box<dyn std::error::Error>,
> {
    let mut stream = tokio::net::TcpStream::connect(proxy_addr).await?;
    stream
        .write_all(format!("CONNECT {HOST}:443 HTTP/1.1\r\nHost: {HOST}:443\r\n\r\n").as_bytes())
        .await?;
    let mut buf = vec![0u8; 1024];
    let mut header = String::new();
    loop {
        let n = stream.read(&mut buf).await?;
        header.push_str(&String::from_utf8_lossy(&buf[..n]));
        if header.contains("\r\n\r\n") {
            break;
        }
    }
    assert!(header.starts_with("HTTP/1.1 200"), "CONNECT: {header}");

    let ca_cert = CertificateDer::from_pem_slice(ca.cert_pem.as_bytes())?;
    let mut roots = rustls::RootCertStore::empty();
    roots.add(ca_cert)?;
    let provider = rustls::crypto::CryptoProvider::get_default()
        .unwrap()
        .clone();
    // ONLY h2 — the regression condition.
    let mut client_config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    client_config.alpn_protocols = vec![b"h2".to_vec()];
    let connector = tokio_rustls::TlsConnector::from(Arc::new(client_config));
    let tls = connector.connect(HOST.try_into()?, stream).await?;
    let negotiated = tls.get_ref().1.alpn_protocol().map(|p| p.to_vec());

    let io = TokioIo::new(tls);
    let (mut sender, conn) =
        hyper::client::conn::http2::handshake(TokioExecutor::new(), io).await?;
    tokio::spawn(async move {
        let _ = conn.await;
    });
    let first = http::Request::builder()
        .uri(format!("https://{HOST}/one"))
        .header("host", HOST)
        .body(Empty::<Bytes>::new())?;
    let second = http::Request::builder()
        .uri(format!("https://{HOST}/two"))
        .header("host", HOST)
        .body(Empty::<Bytes>::new())?;
    let (resp_one, resp_two) =
        tokio::try_join!(sender.send_request(first), sender.send_request(second))?;
    assert_eq!(resp_one.version(), http::Version::HTTP_2);
    assert_eq!(resp_two.version(), http::Version::HTTP_2);
    let status_one = resp_one.status();
    let body_one = resp_one.collect().await?.to_bytes();
    let status_two = resp_two.status();
    let body_two = resp_two.collect().await?.to_bytes();
    Ok((negotiated, (status_one, body_one), (status_two, body_two)))
}

fn header<'a>(record: &'a proxy::TrafficRecord, name: &str) -> Option<&'a str> {
    record
        .response
        .as_ref()?
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .and_then(|(_, values)| values.first())
        .map(String::as_str)
}

#[tokio::test]
async fn mitm_negotiates_and_serves_concurrent_http2_requests() {
    ensure_crypto_provider();

    let tmp = tempfile::tempdir().unwrap();
    // SAFETY: single-threaded setup before proxy worker threads start.
    unsafe { std::env::set_var("HOME", tmp.path()) };
    let ca = RootCa::load_or_create(CaAlgorithm::EcdsaP256).unwrap();
    let (origin_addr, mut received) = spawn_origin().await;

    let proxy_port = free_port().await;
    let proxy_addr: SocketAddr = ([127, 0, 0, 1], proxy_port).into();
    let config = ProxyConfig::builder()
        .listen_sockets(vec![proxy_addr])
        .http_port(proxy_port)
        .disable_https_port()
        .capture_body(true)
        .max_clients(32)
        .build();

    // Pre-sign before listening: a signing failure would otherwise select
    // CONNECT passthrough and attempt to resolve the synthetic hostname.
    let cert_cache = Arc::new(CertCache::new(ca.clone(), 64));
    cert_cache.get_or_sign(HOST).unwrap();
    let policy = proxy::mitm_policy::SharedMitmPolicy::new(true, vec![HOST.into()]);
    let options = ProxyOptions::new(config)
        .with_storage(false)
        .with_policy(ProxyPolicyConfig {
            map_remote_rules: vec![
                MapRemoteRule::new(
                    "local h2 origin one".into(),
                    format!("https://{HOST}/one"),
                    format!("http://{origin_addr}/one"),
                ),
                MapRemoteRule::new(
                    "local h2 origin two".into(),
                    format!("https://{HOST}/two"),
                    format!("http://{origin_addr}/two"),
                ),
            ],
            ..Default::default()
        })
        .with_mitm_policy(policy);
    let runtime = ProxyRuntime::new(options, Some(cert_cache)).await.unwrap();
    let (mut records, _notices) = runtime.run().await.unwrap();
    for _ in 0..50 {
        if tokio::net::TcpStream::connect(proxy_addr).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let result = timeout(Duration::from_secs(10), h2_via_connect(proxy_addr, &ca))
        .await
        .expect("h2 CONNECT must not time out");

    let (negotiated, (status_one, body_one), (status_two, body_two)) =
        result.expect("h2-over-MITM requests should succeed");
    assert_eq!(
        negotiated.as_deref(),
        Some(b"h2".as_slice()),
        "ALPN must select h2"
    );
    assert_eq!(status_one, http::StatusCode::OK);
    assert_eq!(status_two, http::StatusCode::OK);
    assert_eq!(body_one, "one-body");
    assert_eq!(body_two, "two-body");

    // The origin reports both requests before sending its responses.
    let mut origin_requests = HashMap::new();
    for _ in 0..2 {
        let request = timeout(Duration::from_secs(3), received.recv())
            .await
            .expect("origin request timed out")
            .expect("origin channel closed");
        assert_eq!(request.method, http::Method::GET);
        assert_eq!(request.version, http::Version::HTTP_2);
        origin_requests.insert(request.uri.path().to_string(), request.uri.to_string());
    }
    assert_eq!(
        origin_requests.get("/one").map(String::as_str),
        Some(format!("http://{origin_addr}/one").as_str())
    );
    assert_eq!(
        origin_requests.get("/two").map(String::as_str),
        Some(format!("http://{origin_addr}/two").as_str())
    );

    // Captures must retain the original HTTPS identity across the mapping.
    let opening = timeout(Duration::from_secs(3), records.recv())
        .await
        .unwrap()
        .unwrap();
    let established = timeout(Duration::from_secs(3), records.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(opening.request.method, "CONNECT");
    assert_eq!(opening.id, established.id);
    assert_eq!(opening.response.as_ref().unwrap().status_code, 200);
    assert_eq!(established.response.as_ref().unwrap().status_code, 200);
    assert_eq!(
        header(&established, "X-Qianlier-Alpn"),
        Some("h2"),
        "selected ALPN must be recorded"
    );
    assert_eq!(header(&established, "X-Qianlier-Alpn-Offered"), Some("h2"));
    assert_eq!(
        header(&established, "X-Qianlier-Sni-Match"),
        Some("matched")
    );
    assert!(established.timing.network.unwrap().client_tls.is_some());
    assert_eq!(
        established.metadata.inspection_mode,
        Some(proxy::InspectionMode::HttpsMitm)
    );
    assert_eq!(
        established.metadata.tls_version.as_deref(),
        Some("TLS 1.3"),
        "TLS version must be captured from the accepted handshake"
    );
    assert!(
        established.metadata.cipher_suite.is_some(),
        "cipher suite must be captured from the accepted handshake"
    );

    let first = timeout(Duration::from_secs(3), records.recv())
        .await
        .expect("missing first decrypted session")
        .unwrap();
    let second = timeout(Duration::from_secs(3), records.recv())
        .await
        .expect("missing second decrypted session")
        .unwrap();
    assert_eq!(first.request.method, "GET");
    assert_eq!(second.request.method, "GET");
    assert_ne!(
        first.id, second.id,
        "concurrent sub-requests must have distinct record ids"
    );
    assert_eq!(
        first.metadata.connection_id.as_deref(),
        Some(established.id.as_str()),
        "sub-request must share the CONNECT connection id"
    );
    assert_eq!(
        second.metadata.connection_id.as_deref(),
        Some(established.id.as_str())
    );
    assert_ne!(
        first.metadata.connection_id.as_deref(),
        Some(first.id.as_str())
    );
    assert_ne!(
        second.metadata.connection_id.as_deref(),
        Some(second.id.as_str())
    );

    let mut records_by_path = HashMap::new();
    for record in [&first, &second] {
        assert_eq!(
            record.request.uri,
            format!("https://{HOST}{}", record.request.path)
        );
        assert_eq!(record.metadata.http_version, "HTTP/2.0");
        assert!(record.metadata.tls_enabled);
        let response = record.response.as_ref().expect("response recorded");
        assert_eq!(response.status_code, 200);
        let expected_body = match record.request.path.as_str() {
            "/one" => "one-body",
            "/two" => "two-body",
            other => panic!("unexpected request path {other}"),
        };
        let body = response.body.as_ref().expect("response body captured");
        assert_eq!(body.size, expected_body.len());
        match &body.content {
            BodyContent::Text(text) => assert_eq!(text, expected_body),
            other => panic!("expected text body, got {other:?}"),
        }
        records_by_path.insert(record.request.path.clone(), record);
    }
    let mut recorded_paths: Vec<&str> = records_by_path.keys().map(String::as_str).collect();
    recorded_paths.sort();
    assert_eq!(recorded_paths, vec!["/one", "/two"]);

    let samples = [
        first.timing.network.as_deref().unwrap(),
        second.timing.network.as_deref().unwrap(),
    ];
    assert_eq!(samples.iter().filter(|n| n.tcp.is_some()).count(), 1);
    assert_eq!(samples.iter().filter(|n| n.reused == Some(true)).count(), 1);
    assert!(samples.iter().all(|n| n.headers.is_some()
        && n.wait.is_none()
        && n.send.is_none()
        && n.download_bytes == Some(8)));
    eprintln!("MITM concurrent h2 -> local origin {:?}", origin_requests);

    runtime.shutdown();
}
