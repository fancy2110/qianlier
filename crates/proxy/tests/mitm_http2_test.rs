//! Regression test for HTTPS MITM over HTTP/2.
//!
//! The MITM TLS acceptor used to advertise only `http/1.1` in ALPN and serve
//! the decrypted stream with an HTTP/1-only hyper connection. Browsers quietly
//! downgraded to HTTP/1.1, but strict HTTP/2 clients (gRPC, Go's http2
//! transport, many native apps) aborted the TLS handshake, so those sessions
//! could never be intercepted. This test drives a real CONNECT tunnel with a
//! client that offers *only* `h2` and asserts the handshake negotiates h2 and
//! the proxy answers a real HTTP/2 request instead of failing the tunnel.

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
    MapRemoteRule, ProxyConfig, ProxyOptions, ProxyPolicyConfig, ProxyRuntime,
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
    let (tx, received) = mpsc::channel(2);
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let service = service_fn(move |req: hyper::Request<Incoming>| {
            tx.try_send(req.into_parts().0).unwrap();
            async {
                Ok::<_, std::convert::Infallible>(http::Response::new(http_body_util::Full::new(
                    Bytes::from_static(b"h2-body"),
                )))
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
/// only `h2`. Returns the negotiated ALPN and the response status/body.
async fn h2_via_connect(
    proxy_addr: SocketAddr,
    ca: &RootCa,
) -> Result<(Option<Vec<u8>>, http::StatusCode, Bytes), Box<dyn std::error::Error>> {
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
    let req = http::Request::builder()
        .uri(format!("https://{HOST}/"))
        .header("host", HOST)
        .body(Empty::<Bytes>::new())?;
    let other = http::Request::builder()
        .uri(format!("https://{HOST}/"))
        .header("host", HOST)
        .body(Empty::<Bytes>::new())?;
    let (resp, second) = tokio::try_join!(sender.send_request(req), sender.send_request(other))?;
    assert_eq!(second.collect().await?.to_bytes(), "h2-body");
    assert_eq!(resp.version(), http::Version::HTTP_2);
    let status = resp.status();
    let bytes = resp.collect().await?.to_bytes();
    Ok((negotiated, status, bytes))
}

#[tokio::test]
async fn mitm_negotiates_and_serves_http2() {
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
            map_remote_rules: vec![MapRemoteRule::new(
                "local h2 origin".into(),
                format!("https://{HOST}/"),
                format!("http://{origin_addr}/"),
            )],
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

    let (negotiated, status, body) = result.expect("h2-over-MITM request should succeed");
    assert_eq!(
        negotiated.as_deref(),
        Some(b"h2".as_slice()),
        "ALPN must select h2"
    );
    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(body, "h2-body");

    // The origin reports the request before sending its response.
    let request = received
        .try_recv()
        .expect("local origin must receive the GET");
    assert_eq!(request.method, http::Method::GET);
    assert_eq!(request.version, http::Version::HTTP_2);
    assert_eq!(request.uri.to_string(), format!("http://{origin_addr}/"));

    // Captures must retain the original HTTPS identity across the mapping.
    let get = timeout(Duration::from_secs(3), async {
        let opening = records.recv().await.unwrap();
        assert_eq!(opening.request.method, "CONNECT");
        let established = records.recv().await.unwrap();
        assert_eq!(opening.id, established.id);
        assert!(established.timing.network.unwrap().client_tls.is_some());
        assert_eq!(
            established.metadata.inspection_mode,
            Some(proxy::InspectionMode::HttpsMitm)
        );
        records.recv().await.unwrap()
    })
    .await
    .expect("missing decrypted session");
    let second = timeout(Duration::from_secs(3), records.recv())
        .await
        .unwrap()
        .unwrap();
    let samples = [
        get.timing.network.as_deref().unwrap(),
        second.timing.network.as_deref().unwrap(),
    ];
    assert_eq!(samples.iter().filter(|n| n.tcp.is_some()).count(), 1);
    assert_eq!(samples.iter().filter(|n| n.reused == Some(true)).count(), 1);
    assert!(samples.iter().all(|n| n.headers.is_some()
        && n.wait.is_none()
        && n.send.is_none()
        && n.download_bytes == Some(7)));
    assert_eq!(get.request.method, "GET");
    assert_eq!(get.request.uri, format!("https://{HOST}/"));
    assert!(get.metadata.tls_enabled);
    assert_eq!(get.metadata.http_version, "HTTP/2.0");
    eprintln!(
        "MITM {} {} -> local origin {:?} {} {} -> {status}",
        get.request.method, get.request.uri, request.version, request.method, request.uri
    );

    runtime.shutdown();
}
