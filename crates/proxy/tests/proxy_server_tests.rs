//! Integration tests for the proxy server.
//!
//! These tests verify:
//! 1. Proxy server starts and stops cleanly
//! 2. HTTP requests through the proxy are intercepted and forwarded correctly
//! 3. Traffic records contain the expected request/response data

use std::net::SocketAddr;
use std::time::Duration;

use proxy::{
    BodyContent, ProxyConfig, ProxyOptions, ProxyRuntime, TrafficRecord, ensure_crypto_provider,
    start_proxy,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::time::timeout;

// Spawning a trace-test child can keep a duplicate of an open socket until
// exec, even with close-on-exec. Keep spawns outside the reserve/drop
// windows without serializing unrelated listeners or traffic.
static PORT_RESERVATIONS: tokio::sync::RwLock<()> = tokio::sync::RwLock::const_new(());

/// Pick an ephemeral port by binding to port 0, reading the assigned port, then
/// dropping the listener so the proxy can reuse it.  There is a small TOCTOU
/// window but it is acceptable for tests.
async fn ephemeral_port() -> u16 {
    let _reservation = PORT_RESERVATIONS.read().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind to ephemeral port");
    listener.local_addr().expect("local addr").port()
}

/// Build a `ProxyConfig` that listens only on the given HTTP port and disables
/// the HTTPS listener (avoids TLS cert issues in tests).
fn test_config(http_port: u16) -> ProxyConfig {
    ProxyConfig::builder()
        .listen_sockets(vec![([127, 0, 0, 1], http_port).into()])
        .http_port(http_port)
        .disable_https_port()
        .capture_body(true)
        .max_clients(32)
        .build()
}

/// Helper: start a proxy with in-memory storage and return the runtime + traffic
/// receiver.
async fn start_test_proxy(
    http_port: u16,
) -> (ProxyRuntime, mpsc::UnboundedReceiver<TrafficRecord>) {
    start_test_proxy_with_config(test_config(http_port)).await
}

async fn start_test_proxy_with_config(
    config: ProxyConfig,
) -> (ProxyRuntime, mpsc::UnboundedReceiver<TrafficRecord>) {
    let port = config.http_port.expect("HTTP listener");
    assert_eq!(
        config.listen_sockets,
        [SocketAddr::from(([127, 0, 0, 1], port))]
    );
    assert_eq!(config.https_port, None);
    let options = ProxyOptions::new(config).with_storage(false);
    let runtime = ProxyRuntime::new(options, None)
        .await
        .expect("ProxyRuntime::new should succeed");
    let (receiver, _notice_receiver) = runtime
        .run()
        .await
        .expect("ProxyRuntime::run should succeed");
    (runtime, receiver)
}

/// Wait until the proxy is actually accepting connections on `addr`.
async fn wait_for_listener(addr: SocketAddr) {
    for _ in 0..50 {
        if tokio::net::TcpStream::connect(addr).await.is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("proxy never started listening on {}", addr);
}

// ---------------------------------------------------------------------------
// 1.  Start / Stop
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_crypto_provider_installs_without_panic() {
    // Calling twice must be idempotent.
    ensure_crypto_provider();
    ensure_crypto_provider();
}

#[tokio::test]
async fn test_proxy_runtime_creates_successfully() {
    ensure_crypto_provider();
    let port = ephemeral_port().await;
    let config = test_config(port);
    let options = ProxyOptions::new(config).with_storage(false);
    let runtime = ProxyRuntime::new(options, None).await;
    assert!(
        runtime.is_ok(),
        "ProxyRuntime::new failed: {:?}",
        runtime.err()
    );
}

#[tokio::test]
async fn test_proxy_start_and_stop() {
    ensure_crypto_provider();
    let port = ephemeral_port().await;
    let (runtime, _receiver) = start_test_proxy(port).await;

    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    wait_for_listener(addr).await;

    // The proxy should accept a TCP connection.
    let stream = tokio::net::TcpStream::connect(addr).await;
    assert!(stream.is_ok(), "should be able to connect to proxy");
    drop(stream);

    // Shutdown.
    runtime.shutdown();
    // Give background tasks a moment to finish.
    tokio::time::sleep(Duration::from_millis(200)).await;

    // After shutdown the port should no longer be accepting.
    let stream = tokio::net::TcpStream::connect(addr).await;
    assert!(stream.is_err(), "proxy should have stopped listening");
}

#[tokio::test]
async fn test_loopback_only_listener_collision_release_and_restart() {
    let _reservation = PORT_RESERVATIONS.read().await;
    ensure_crypto_provider();
    let reserved = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = reserved.local_addr().unwrap();
    let config = test_config(addr.port());
    assert_eq!(config.listen_sockets, [addr]);
    assert_eq!(config.https_port, None);
    let runtime = ProxyRuntime::new(ProxyOptions::new(config).with_storage(false), None)
        .await
        .unwrap();
    let error = runtime
        .run()
        .await
        .err()
        .expect("must not fall back to another address");
    assert!(error.to_string().contains(&addr.to_string()), "{error}");
    runtime.shutdown();
    drop(reserved);
    for round in 1..=2 {
        let (runtime, _records) = start_test_proxy(addr.port()).await;
        assert!(tokio::net::TcpListener::bind(addr).await.is_err());
        runtime.shutdown();
        let rebound = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if let Ok(listener) = tokio::net::TcpListener::bind(addr).await {
                    break listener;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("test listener released");
        assert_eq!(rebound.local_addr().unwrap(), addr);
        eprintln!("pid={} round={round} released {addr}", std::process::id());
    }
}

#[tokio::test]
async fn test_start_proxy_convenience_function() {
    ensure_crypto_provider();
    let port = ephemeral_port().await;
    let config = test_config(port);
    let options = ProxyOptions::new(config).with_storage(false);
    let runtime = start_proxy(options).await;
    assert!(runtime.is_ok());
    runtime.expect("runtime").shutdown();
}

// ---------------------------------------------------------------------------
// 2.  HTTP Interception
// ---------------------------------------------------------------------------

/// Spawn a tiny HTTP "origin" server that always responds with a fixed body.
/// Returns the address it is listening on.
async fn spawn_origin_server(body: &'static str) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind origin");
    let addr = listener.local_addr().expect("origin addr");

    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let io = hyper_util::rt::TokioIo::new(stream);
            let service = hyper::service::service_fn(move |_req| {
                let response_body = body.to_string();
                async move {
                    Ok::<_, std::convert::Infallible>(
                        http::Response::builder()
                            .status(200)
                            .header("content-type", "text/plain")
                            .body(http_body_util::Full::new(bytes::Bytes::from(response_body)))
                            .expect("build response"),
                    )
                }
            });
            tokio::spawn(async move {
                if let Err(e) = hyper_util::server::conn::auto::Builder::new(
                    hyper_util::rt::TokioExecutor::new(),
                )
                .serve_connection(io, service)
                .await
                {
                    eprintln!("origin connection error: {}", e);
                }
            });
        }
    });

    addr
}

async fn spawn_tcp_echo_server() -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind echo origin");
    let addr = listener.local_addr().expect("echo origin addr");

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buffer = [0_u8; 1024];
                while let Ok(bytes_read) = stream.read(&mut buffer).await {
                    if bytes_read == 0 {
                        break;
                    }
                    if stream.write_all(&buffer[..bytes_read]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });

    addr
}

/// Send an HTTP request *through* the proxy by constructing an absolute-form
/// URI (the way an HTTP/1.1 proxy client does).
async fn send_via_proxy(
    proxy_addr: SocketAddr,
    target_url: &str,
) -> Result<(http::StatusCode, String), Box<dyn std::error::Error>> {
    let stream = tokio::net::TcpStream::connect(proxy_addr).await?;
    let io = hyper_util::rt::TokioIo::new(stream);

    let (mut sender, conn) = hyper::client::conn::http1::handshake(io).await?;
    tokio::spawn(async move {
        if let Err(e) = conn.await {
            eprintln!("proxy client connection error: {}", e);
        }
    });

    let req = http::Request::builder()
        .method("GET")
        .uri(target_url)
        .header("host", "localhost")
        .body(http_body_util::Empty::<bytes::Bytes>::new())?;

    let response = sender.send_request(req).await?;
    let status = response.status();
    let body_bytes = http_body_util::BodyExt::collect(response.into_body())
        .await?
        .to_bytes();
    let body_str = String::from_utf8_lossy(&body_bytes).to_string();

    Ok((status, body_str))
}

async fn send_connect_echo(
    proxy_addr: SocketAddr,
    target_addr: SocketAddr,
) -> Result<String, Box<dyn std::error::Error>> {
    let mut stream = tokio::net::TcpStream::connect(proxy_addr).await?;
    let request = format!(
        "CONNECT {} HTTP/1.1\r\nHost: {}\r\n\r\n",
        target_addr, target_addr
    );
    stream.write_all(request.as_bytes()).await?;

    let mut response = Vec::new();
    let mut byte = [0_u8; 1];
    while !response.ends_with(b"\r\n\r\n") {
        let bytes_read = stream.read(&mut byte).await?;
        if bytes_read == 0 {
            break;
        }
        response.push(byte[0]);
    }

    let response_text = String::from_utf8_lossy(&response);
    if !response_text.starts_with("HTTP/1.1 200") {
        return Err(format!("unexpected CONNECT response: {}", response_text).into());
    }

    stream.write_all(b"ping-through-connect").await?;
    let mut echoed = vec![0_u8; "ping-through-connect".len()];
    stream.read_exact(&mut echoed).await?;

    Ok(String::from_utf8(echoed)?)
}

#[tokio::test]
async fn test_proxy_forwards_http_request() {
    ensure_crypto_provider();

    let origin_body = "hello from origin";
    let origin_addr = spawn_origin_server(origin_body).await;

    let proxy_port = ephemeral_port().await;
    let (runtime, _receiver) = start_test_proxy(proxy_port).await;

    let proxy_addr: SocketAddr = ([127, 0, 0, 1], proxy_port).into();
    wait_for_listener(proxy_addr).await;

    let target_url = format!("http://{}/test-path?q=1", origin_addr);

    let result = timeout(
        Duration::from_secs(5),
        send_via_proxy(proxy_addr, &target_url),
    )
    .await;

    let (status, body) = result
        .expect("request should not time out")
        .expect("request should succeed");

    assert_eq!(status, 200, "origin should return 200");
    assert_eq!(body, origin_body, "body should match origin response");

    runtime.shutdown();
}

#[tokio::test]
async fn test_connect_passthrough_relays_bytes() {
    ensure_crypto_provider();

    let origin_addr = spawn_tcp_echo_server().await;
    let proxy_port = ephemeral_port().await;
    let (runtime, mut receiver) = start_test_proxy(proxy_port).await;

    let proxy_addr: SocketAddr = ([127, 0, 0, 1], proxy_port).into();
    wait_for_listener(proxy_addr).await;

    let echoed = timeout(
        Duration::from_secs(5),
        send_connect_echo(proxy_addr, origin_addr),
    )
    .await
    .expect("CONNECT tunnel should not time out")
    .expect("CONNECT tunnel should relay bytes");

    assert_eq!(echoed, "ping-through-connect");

    let record = timeout(Duration::from_secs(5), receiver.recv())
        .await
        .expect("traffic record should arrive")
        .expect("traffic receiver should stay open");
    assert_eq!(record.request.method, "CONNECT");
    let n = record.timing.network.as_ref().unwrap();
    assert!(n.dial.is_some() && n.dns.is_none() && n.tls.is_none() && n.client_tls.is_none());
    assert_eq!(n.peer, Some(origin_addr.ip()));
    assert_eq!(record.response.as_ref().map(|r| r.status_code), Some(200));

    runtime.shutdown();
}

// ---------------------------------------------------------------------------
// 3.  Traffic Record Validation
// ---------------------------------------------------------------------------

#[tokio::test]
async fn test_traffic_record_captures_request_and_response() {
    ensure_crypto_provider();

    let origin_body = "intercepted-body-content";
    let origin_addr = spawn_origin_server(origin_body).await;

    let proxy_port = ephemeral_port().await;
    let (runtime, mut receiver) = start_test_proxy(proxy_port).await;

    let proxy_addr: SocketAddr = ([127, 0, 0, 1], proxy_port).into();
    wait_for_listener(proxy_addr).await;

    let target_url = format!("http://{}/api/data?key=value", origin_addr);

    let (_status, _body) = timeout(
        Duration::from_secs(5),
        send_via_proxy(proxy_addr, &target_url),
    )
    .await
    .expect("should not time out")
    .expect("request should succeed");

    // Read the traffic record the proxy should have emitted.
    let record = timeout(Duration::from_secs(5), receiver.recv())
        .await
        .expect("should receive record before timeout")
        .expect("channel should not be closed");

    // -- Request assertions --
    assert_eq!(record.request.method, "GET");
    assert!(
        record.request.path.contains("/api/data"),
        "path should contain '/api/data', got '{}'",
        record.request.path,
    );

    // -- Response assertions --
    let response = record
        .response
        .as_ref()
        .expect("traffic record should contain a response");
    assert_eq!(response.status_code, 200);
    assert_eq!(response.content_type.as_deref().unwrap_or(""), "text/plain",);
    let response_body = response
        .body
        .as_ref()
        .expect("traffic record should contain response body");
    match &response_body.content {
        BodyContent::Text(text) => assert_eq!(text, origin_body),
        other => panic!("response body should be text, got {:?}", other),
    }

    // -- Timing assertions --
    assert!(record.timing.start_time > 0, "start_time should be set",);
    assert!(
        record.timing.end_time.is_some(),
        "end_time should be set after response",
    );
    assert!(
        record.timing.total_duration_ms.is_some(),
        "total_duration_ms should be computed",
    );

    // -- Metadata assertions --
    assert!(!record.metadata.tls_enabled, "plain HTTP should not be TLS");

    runtime.shutdown();
}

#[tokio::test]
async fn test_response_metadata_is_recorded_when_body_capture_is_disabled() {
    ensure_crypto_provider();

    let origin_addr = spawn_origin_server("metadata-only-body").await;
    let proxy_port = ephemeral_port().await;
    let config = ProxyConfig::builder()
        .listen_sockets(vec![([127, 0, 0, 1], proxy_port).into()])
        .http_port(proxy_port)
        .disable_https_port()
        .capture_body(false)
        .max_clients(32)
        .build();
    let (runtime, mut receiver) = start_test_proxy_with_config(config).await;

    let proxy_addr: SocketAddr = ([127, 0, 0, 1], proxy_port).into();
    wait_for_listener(proxy_addr).await;
    let target_url = format!("http://{}/metadata-only", origin_addr);
    send_via_proxy(proxy_addr, &target_url)
        .await
        .expect("request should succeed");

    let record = timeout(Duration::from_secs(5), receiver.recv())
        .await
        .expect("traffic record should arrive")
        .expect("traffic receiver should stay open");
    let response = record
        .response
        .expect("response metadata should be recorded");
    assert_eq!(response.status_code, 200);
    assert_eq!(response.content_type.as_deref(), Some("text/plain"));
    assert!(response.body.is_none());
    assert!(record.timing.network.unwrap().streaming);
    let final_row = timeout(Duration::from_secs(2), receiver.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(final_row.id, record.id);
    let measured = final_row.timing.network.unwrap();
    assert!(measured.finished_stream && !measured.streaming);
    assert_eq!(measured.download_bytes, Some(18));

    runtime.shutdown();
}

#[tokio::test]
async fn test_multiple_requests_produce_multiple_records() {
    ensure_crypto_provider();

    let origin_addr = spawn_origin_server("ok").await;
    let proxy_port = ephemeral_port().await;
    let (runtime, mut receiver) = start_test_proxy(proxy_port).await;

    let proxy_addr: SocketAddr = ([127, 0, 0, 1], proxy_port).into();
    wait_for_listener(proxy_addr).await;

    let request_count = 3usize;
    for i in 0..request_count {
        let url = format!("http://{}/req/{}", origin_addr, i);
        timeout(Duration::from_secs(5), send_via_proxy(proxy_addr, &url))
            .await
            .expect("should not time out")
            .expect("request should succeed");
    }

    let mut records: Vec<TrafficRecord> = Vec::new();
    for _ in 0..request_count {
        let record = timeout(Duration::from_secs(5), receiver.recv())
            .await
            .expect("should receive record before timeout")
            .expect("channel should not be closed");
        records.push(record);
    }

    assert_eq!(records.len(), request_count);

    // All records should have unique IDs.
    let mut ids: Vec<&str> = records.iter().map(|r| r.id.as_str()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), request_count, "all record IDs should be unique");

    // All records should have a 200 response.
    for record in &records {
        let status = record.response.as_ref().map(|r| r.status_code).unwrap_or(0);
        assert_eq!(status, 200);
    }

    // Each request path should be unique and contain /req/<i>.
    let paths: Vec<&str> = records.iter().map(|r| r.request.path.as_str()).collect();
    for i in 0..request_count {
        let expected_suffix = format!("/req/{}", i);
        assert!(
            paths.iter().any(|p| p.contains(&expected_suffix)),
            "should find path ending with '{}' in {:?}",
            expected_suffix,
            paths,
        );
    }

    runtime.shutdown();
}

#[tokio::test]
async fn test_traffic_record_serialization_roundtrip() {
    ensure_crypto_provider();

    let origin_addr = spawn_origin_server("roundtrip").await;
    let proxy_port = ephemeral_port().await;
    let (runtime, mut receiver) = start_test_proxy(proxy_port).await;

    let proxy_addr: SocketAddr = ([127, 0, 0, 1], proxy_port).into();
    wait_for_listener(proxy_addr).await;

    let url = format!("http://{}/json-test", origin_addr);
    timeout(Duration::from_secs(5), send_via_proxy(proxy_addr, &url))
        .await
        .expect("should not time out")
        .expect("request should succeed");

    let record = timeout(Duration::from_secs(5), receiver.recv())
        .await
        .expect("should receive record")
        .expect("channel open");

    // Serialize to JSON and back.
    let json = record.to_json().expect("serialize to json");
    let parsed = TrafficRecord::from_json(&json).expect("deserialize from json");

    assert_eq!(record.id, parsed.id);
    assert_eq!(record.request.method, parsed.request.method);
    assert_eq!(record.request.path, parsed.request.path);
    assert_eq!(
        record.response.as_ref().map(|r| r.status_code),
        parsed.response.as_ref().map(|r| r.status_code),
    );

    runtime.shutdown();
}

// ---------------------------------------------------------------------------
// 3.  Local listener endpoints (/cert)
// ---------------------------------------------------------------------------

/// `GET <target_url>` through the proxy, returning status, headers and body.
async fn send_and_read(
    proxy_addr: SocketAddr,
    target_url: &str,
) -> Result<(http::StatusCode, http::HeaderMap, String), Box<dyn std::error::Error>> {
    let stream = tokio::net::TcpStream::connect(proxy_addr).await?;
    let io = hyper_util::rt::TokioIo::new(stream);
    let (mut sender, conn) = hyper::client::conn::http1::handshake(io).await?;
    tokio::spawn(async move {
        if let Err(e) = conn.await {
            eprintln!("proxy client connection error: {}", e);
        }
    });
    let req = http::Request::builder()
        .method("GET")
        .uri(target_url)
        .header("host", "localhost")
        .body(http_body_util::Empty::<bytes::Bytes>::new())?;
    let response = sender.send_request(req).await?;
    let status = response.status();
    let headers = response.headers().clone();
    let body = http_body_util::BodyExt::collect(response.into_body())
        .await?
        .to_bytes();
    Ok((status, headers, String::from_utf8_lossy(&body).to_string()))
}

// Tracing caches callsite interest process-wide. A parallel request without a
// subscriber can disable the /cert debug event before this test observes it.
// Run only the capturing test in a fresh process, leaving the suite parallel.
async fn trace_test_child(name: &str) -> Option<std::path::PathBuf> {
    const DONE: &str = "QIANLIER_CERT_TRACE_DONE";
    if let Some(path) = std::env::var_os(DONE) {
        return Some(path.into());
    }
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("passed");
    let mut child = {
        let _spawn = PORT_RESERVATIONS.write().await;
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name])
            .env(DONE, &marker)
            .spawn()
            .unwrap()
    };
    let status = child.wait().unwrap();
    // An exact filter matching zero tests also exits successfully.
    assert!(status.success() && marker.is_file());
    None
}

// These current-thread tests capture tracing from the proxy tasks on their
// own executor. Never print the buffer, even on assertion failure.
#[derive(Clone, Default)]
struct TraceBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
impl std::io::Write for TraceBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl TraceBuffer {
    fn capture(&self) -> tracing::subscriber::DefaultGuard {
        let writer = self.clone();
        tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_writer(move || writer.clone())
                .with_max_level(tracing::Level::TRACE)
                .with_ansi(false)
                .finish(),
        )
    }

    fn assert_redacted(&self, path: &std::path::Path, extra: &[&str]) {
        let bytes = self.0.lock().unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("proxy.request.received") && text.contains("/cert"));
        for needle in [
            "SECRET-MARKER",
            "-----BEGIN",
            "PRIVATE KEY",
            path.to_str().unwrap(),
            path.file_name().unwrap().to_str().unwrap(),
        ]
        .iter()
        .chain(extra)
        {
            assert!(!text.contains(needle));
        }
    }
}

async fn verify_traffic_stream(
    addr: SocketAddr,
    mut records: mpsc::UnboundedReceiver<TrafficRecord>,
    runtime: ProxyRuntime,
) {
    // A normal GET through the same runtime must traverse the relay. After
    // shutdown, drain to EOF so a delayed local record cannot go unnoticed.
    let origin = spawn_origin_server("control").await;
    timeout(Duration::from_secs(5), async {
        let url = format!("http://{origin}/control");
        let (status, body) = send_via_proxy(addr, &url).await.unwrap();
        assert!(status == http::StatusCode::OK && body == "control");
        let record = records.recv().await.expect("live control stream");
        assert!(record.request.path == "/control");
        assert!(matches!(
            records.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));
        runtime.shutdown();
        drop(runtime);
        assert!(records.recv().await.is_none());
    })
    .await
    .expect("proxy relay did not complete");
}

fn assert_public_headers(headers: &http::HeaderMap) {
    assert!(headers[http::header::CONTENT_TYPE] == "application/x-x509-ca-cert");
    assert!(headers[http::header::CACHE_CONTROL] == "no-store");
    assert!(
        headers[http::header::CONTENT_DISPOSITION] == r#"inline; filename="qianlier-root-ca.pem""#
    );
}

fn assert_guidance(headers: &http::HeaderMap, body: &str, message: &str) {
    let expected = format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>Qianlier root CA</title></head><body style="font-family:-apple-system,sans-serif;padding:2em;line-height:1.5"><h1>Qianlier root CA</h1><p>{message}</p></body></html>"#
    );
    assert!(body == expected);
    assert!(headers[http::header::CACHE_CONTROL] == "no-store");
    assert!(headers[http::header::CONTENT_TYPE] == "text/html; charset=utf-8");
    for (name, value) in headers {
        let value = value.to_str().unwrap();
        match name.as_str() {
            "cache-control" => assert!(value == "no-store"),
            "content-type" => assert!(value == "text/html; charset=utf-8"),
            "content-length" => assert!(value == body.len().to_string()),
            "date" => assert!(
                time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc2822)
                    .is_ok()
            ),
            _ => panic!("unexpected certificate response header"),
        }
    }
}

#[tokio::test]
async fn test_root_ca_is_downloadable_from_the_proxy_port() {
    let Some(done) = trace_test_child("test_root_ca_is_downloadable_from_the_proxy_port").await
    else {
        return;
    };
    let traces = TraceBuffer::default();
    let _guard = traces.capture();
    ensure_crypto_provider();
    let key = rcgen::KeyPair::generate().unwrap();
    let mut params = rcgen::CertificateParams::default();
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let pem = params.self_signed(&key).unwrap().pem();

    let ca_dir = tempfile::tempdir().expect("temp CA dir");
    let ca_path = ca_dir.path().join("root-ca.pem");
    std::fs::write(&ca_path, &pem).expect("write test CA");

    let proxy_port = ephemeral_port().await;
    let config = ProxyConfig::builder()
        .listen_sockets(vec![([127, 0, 0, 1], proxy_port).into()])
        .http_port(proxy_port)
        .disable_https_port()
        .capture_body(true)
        .max_clients(32)
        .local_cert_page(proxy::LocalCertPage::new(&ca_path))
        .build();
    let (runtime, receiver) = start_test_proxy_with_config(config).await;

    let proxy_addr: SocketAddr = ([127, 0, 0, 1], proxy_port).into();
    wait_for_listener(proxy_addr).await;

    // A device with a manual proxy configured sends the absolute-form URL of
    // the Mac's own listener; this must not be forwarded to itself.
    let url = format!("http://127.0.0.1:{proxy_port}/cert");
    let (status, headers, body) = timeout(Duration::from_secs(5), send_and_read(proxy_addr, &url))
        .await
        .expect("should not time out")
        .expect("request should succeed");

    assert_eq!(status, http::StatusCode::OK);
    assert_eq!(
        headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/x-x509-ca-cert"),
    );
    assert!(body == pem);
    assert_public_headers(&headers);

    // Replace a previously displayed public certificate. No prior validation
    // grants read access to replacement bytes, even for the same URL.
    let replacement = ca_dir.path().join("replacement");
    for content in [
        key.serialize_pem(),
        format!("{pem}{}", key.serialize_pem()),
        format!("{pem}{pem}"),
        "SECRET-MARKER".to_string(),
        "x".repeat(65537),
    ] {
        std::fs::write(&replacement, &content).unwrap();
        std::fs::rename(&replacement, &ca_path).unwrap();
        assert_cert_denied(proxy_addr, &url).await;
        assert!(std::fs::read(&ca_path).unwrap() == content.as_bytes());
    }
    std::fs::remove_file(&ca_path).unwrap();
    #[cfg(unix)]
    {
        std::fs::write(&replacement, &pem).unwrap();
        std::os::unix::fs::symlink(&replacement, &ca_path).unwrap();
        assert_cert_denied(proxy_addr, &url).await;
        std::fs::remove_file(&ca_path).unwrap();
    }
    std::fs::create_dir(&ca_path).unwrap();
    assert_cert_denied(proxy_addr, &url).await;
    std::fs::remove_dir(&ca_path).unwrap();
    std::fs::write(&ca_path, &pem).unwrap();
    let (status, headers, body) = send_and_read(proxy_addr, &url).await.unwrap();
    assert_public_headers(&headers);
    assert!(status == http::StatusCode::OK && body == pem);

    verify_traffic_stream(proxy_addr, receiver, runtime).await;
    traces.assert_redacted(
        &ca_path,
        &[
            pem.lines().nth(1).unwrap(),
            key.serialize_pem().lines().nth(1).unwrap(),
        ],
    );
    std::fs::File::create_new(done).unwrap();
}

async fn assert_cert_denied(addr: SocketAddr, url: &str) {
    let (status, headers, body) = timeout(Duration::from_secs(5), send_and_read(addr, url))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(status, http::StatusCode::FORBIDDEN);
    assert_guidance(
        &headers,
        &body,
        "The public certificate is unavailable. Check the CA in Qianlier Settings.",
    );
}

#[tokio::test]
async fn test_cert_page_explains_missing_ca() {
    let Some(done) = trace_test_child("test_cert_page_explains_missing_ca").await else {
        return;
    };
    let traces = TraceBuffer::default();
    let _guard = traces.capture();
    ensure_crypto_provider();
    let ca_dir = tempfile::tempdir().expect("temp CA dir");
    let missing = ca_dir.path().join("not-generated-yet.pem");
    let proxy_port = ephemeral_port().await;
    let config = ProxyConfig::builder()
        .listen_sockets(vec![([127, 0, 0, 1], proxy_port).into()])
        .http_port(proxy_port)
        .disable_https_port()
        .capture_body(true)
        .max_clients(32)
        .local_cert_page(proxy::LocalCertPage::new(&missing))
        .build();
    let (runtime, receiver) = start_test_proxy_with_config(config).await;
    let proxy_addr: SocketAddr = ([127, 0, 0, 1], proxy_port).into();
    wait_for_listener(proxy_addr).await;

    let url = format!("http://127.0.0.1:{proxy_port}/cert");
    let (status, headers, body) = timeout(Duration::from_secs(5), send_and_read(proxy_addr, &url))
        .await
        .expect("should not time out")
        .expect("request should succeed");

    assert_eq!(status, http::StatusCode::OK);
    assert_guidance(
        &headers,
        &body,
        "The root CA has not been generated yet. Add the exact host in Qianlier → Settings → Connection and restart the proxy, then reload this page. Only listed hosts with matching SNI can be inspected.",
    );
    assert!(!missing.exists());
    verify_traffic_stream(proxy_addr, receiver, runtime).await;
    traces.assert_redacted(&missing, &[]);
    std::fs::File::create_new(done).unwrap();
}

#[tokio::test]
async fn capture_cap_preserves_full_upload_and_echo() {
    use http_body_util::BodyExt;
    use hyper_util::rt::TokioIo;

    ensure_crypto_provider();
    const CAP: usize = 2 * 1024 * 1024;
    for (size, chunked, rewrite, capture) in [
        (0, true, false, false),
        (10, true, false, false),
        (0, true, false, true),
        (0, false, false, true),
        (CAP - 1, false, false, true),
        (CAP, false, false, true),
        (CAP + 4, false, false, true),
        (CAP - 1, true, false, true),
        (CAP, true, false, true),
        (CAP + 4, true, false, true),
        (16 * 1024 * 1024 + 4, false, false, true),
        (16 * 1024 * 1024 + 4, true, false, true),
        (CAP + 4, false, true, true),
    ] {
        eprintln!("echo size={size} chunked={chunked} rewrite={rewrite} capture={capture}");
        let origin = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = origin.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = origin.accept().await.unwrap();
            let echo = hyper::service::service_fn(
                move |request: http::Request<hyper::body::Incoming>| async move {
                    assert_eq!(request.headers().contains_key("x-body-test"), rewrite);
                    let bytes = request.into_body().collect().await?.to_bytes();
                    Ok::<_, hyper::Error>(
                        http::Response::builder()
                            .header("content-type", "text/plain")
                            .body(wire_body(bytes, chunked))
                            .unwrap(),
                    )
                },
            );
            hyper::server::conn::http1::Builder::new()
                .serve_connection(TokioIo::new(stream), echo)
                .await
                .unwrap();
        });
        let port = ephemeral_port().await;
        let mut config = test_config(port);
        config.max_body_capture_size = CAP;
        config.capture_body = capture;
        let mut policy = proxy::ProxyPolicyConfig::default();
        if rewrite {
            let mut rule = proxy::RewriteRule::new("header".into(), "/echo".into());
            rule.actions.push(proxy::RewriteAction::SetHeader {
                name: "x-body-test".into(),
                value: "active".into(),
            });
            policy.rewrite_rules.push(rule);
        }
        let options = ProxyOptions::new(config)
            .with_storage(false)
            .with_policy(policy);
        let runtime = ProxyRuntime::new(options, None).await.unwrap();
        let (mut receiver, _notices) = runtime.run().await.unwrap();
        let proxy = SocketAddr::from(([127, 0, 0, 1], port));
        wait_for_listener(proxy).await;
        let stream = tokio::net::TcpStream::connect(proxy).await.unwrap();
        let (mut client, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .unwrap();
        tokio::spawn(connection);
        let payload = if size == 0 {
            bytes::Bytes::new()
        } else {
            bytes::Bytes::from("x".repeat(size - 4) + "tail")
        };
        let request = http::Request::post(format!("http://{addr}/echo"))
            .header("host", addr.to_string())
            .header("content-type", "text/plain")
            .body(wire_body(payload.clone(), chunked))
            .unwrap();
        timeout(Duration::from_secs(10), async {
            let result = client.send_request(request).await;
            let record = receiver.recv().await.unwrap();
            let echo = result
                .unwrap()
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes();
            assert!(echo == payload);
            let measured = record.timing.network.as_ref().unwrap();
            assert_eq!(measured.upload_bytes,Some(size as u64));
            if !measured.streaming {
                assert_eq!(measured.download_bytes,Some(size as u64));
            }
            if !capture {
                assert_eq!(record.request.body_omitted(), size != 0);
                return;
            }
            if size > 16 * 1024 * 1024 {
                let restored = TrafficRecord::from_json(&record.to_json().unwrap()).unwrap();
                assert!(restored.request.body_omitted());
                assert_eq!(restored.request.body.unwrap().size,if chunked {0} else {size});
                assert!(record.response.unwrap().body_omitted);
                return;
            }
            assert!(!record.request.body_omitted());
            if size == 0 {
                assert!(matches!(record.request.body.unwrap().content,BodyContent::Empty));
                return;
            }
            let upload = record.request.body.unwrap();
            let captured = size.min(CAP);
            let download = record.response.unwrap().body.unwrap();
            for body in [upload, download] {
                assert_eq!(
                    (body.size, body.truncated, body.retained_bytes()),
                    (size, size > CAP, captured)
                );
                assert!(
                    matches!(body.content, BodyContent::Text(t) if t.as_bytes() == &payload[..captured])
                );
            }
        })
        .await
        .unwrap();
        runtime.shutdown();
    }
}

fn wire_body(
    bytes: bytes::Bytes,
    chunked: bool,
) -> http_body_util::combinators::BoxBody<bytes::Bytes, std::convert::Infallible> {
    use http_body_util::{BodyExt, Full};
    if chunked {
        let frame = hyper::body::Frame::data(bytes);
        http_body_util::StreamBody::new(futures::stream::iter([Ok(frame)])).boxed()
    } else {
        Full::new(bytes).boxed()
    }
}

#[tokio::test]
async fn response_breakpoint_forwards_binary_bytes() {
    for chunked in [true, false] {
        timeout(
            Duration::from_secs(10),
            response_case(16, chunked, true, Policy::Forward),
        )
        .await
        .unwrap();
        timeout(
            Duration::from_secs(10),
            response_case(
                proxy::MAX_BODY_CAPTURE_SIZE + 4,
                chunked,
                true,
                Policy::Forward,
            ),
        )
        .await
        .unwrap();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Policy {
    Forward,
    Abort,
    Edit,
    Header,
    Replace,
}

#[tokio::test]
async fn response_limits_apply_to_rewrites_and_paused_streams() {
    use proxy::{MAX_BODY_CAPTURE_SIZE as CAP, MAX_BUFFERED_BODY_BYTES as MAX};
    for chunked in [false, true] {
        for (size, action) in [
            (0, Policy::Edit),
            (CAP, Policy::Edit),
            (CAP + 1, Policy::Forward),
            (CAP + 1, Policy::Header),
            (MAX, Policy::Forward),
            (MAX + 1, Policy::Forward),
            (MAX + 1, Policy::Abort),
            (MAX + 1, Policy::Header),
            (MAX + 1, Policy::Replace),
        ] {
            eprintln!("response size={size} chunked={chunked} action={action:?}");
            timeout(
                Duration::from_secs(15),
                response_case(size, chunked, false, action),
            )
            .await
            .unwrap();
        }
    }
}

async fn response_case(size: usize, chunked: bool, binary: bool, action: Policy) {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use http_body_util::{BodyExt, Empty};
    use hyper_util::rt::TokioIo;
    use proxy::breakpoint::{BreakpointDecision, BreakpointPhase, BreakpointRule};
    ensure_crypto_provider();
    let mut source = vec![b'x'; size];
    if binary {
        source[0] = 0xff;
    }
    let payload = bytes::Bytes::from(source);
    let origin = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = origin.local_addr().unwrap();
    let data = payload.clone();
    let origin_task = tokio::spawn(async move {
        let (stream, _) = origin.accept().await.unwrap();
        let service = hyper::service::service_fn(move |_| {
            let body = wire_body(data.clone(), chunked);
            async move {
                Ok::<_, hyper::Error>(
                    http::Response::builder()
                        .header("content-type", "text/plain")
                        .body(body)
                        .unwrap(),
                )
            }
        });
        hyper::server::conn::http1::Builder::new()
            .keep_alive(false)
            .serve_connection(TokioIo::new(stream), service)
            .await
    });
    let port = ephemeral_port().await;
    let mut policy = proxy::ProxyPolicyConfig::default();
    let rewrite = matches!(action, Policy::Header | Policy::Replace);
    if rewrite {
        let mut rule = proxy::RewriteRule::new("header".into(), "/probe".into());
        rule.actions.push(proxy::RewriteAction::SetHeader {
            name: "x-probe".into(),
            value: "yes".into(),
        });
        if action == Policy::Replace {
            rule.actions.push(proxy::RewriteAction::SetBody {
                body: "edited".into(),
            });
        }
        policy.rewrite_rules.push(rule);
    } else {
        policy.breakpoint_rules.push(BreakpointRule::new(
            "pass".into(),
            "/probe".into(),
            BreakpointPhase::Response,
        ));
    }
    let options = ProxyOptions::new(test_config(port))
        .with_storage(false)
        .with_policy(policy);
    let runtime = ProxyRuntime::new(options, None).await.unwrap();
    let mut hits = runtime.subscribe_breakpoints();
    let (mut records, _notice) = runtime.run().await.unwrap();
    let server = SocketAddr::from(([127, 0, 0, 1], port));
    wait_for_listener(server).await;
    let io = TokioIo::new(tokio::net::TcpStream::connect(server).await.unwrap());
    let (mut sender, conn) = hyper::client::conn::http1::handshake(io).await.unwrap();
    tokio::spawn(conn);
    let req = http::Request::get(format!("http://{addr}/probe"))
        .header("host", addr.to_string())
        .body(Empty::<bytes::Bytes>::new())
        .unwrap();
    let pass = async {
        if rewrite {
            return;
        }
        let hit = hits.recv().await.unwrap();
        assert_eq!(hit.phase, BreakpointPhase::Response);
        let editable = !binary && size <= proxy::MAX_BODY_CAPTURE_SIZE;
        assert_eq!(hit.message.body.is_some(), editable);
        if editable {
            assert!(hit.message.body.as_ref().unwrap().as_bytes() == payload);
        }
        let mut message = hit.message;
        message.body = Some("edited".into());
        let edit = BreakpointDecision::ReplaceAndForward { message };
        if !editable {
            assert!(runtime.respond_breakpoint(&hit.id, edit.clone()).is_err());
        }
        let decision = match action {
            Policy::Abort => BreakpointDecision::Abort,
            Policy::Edit => edit,
            _ => BreakpointDecision::Forward,
        };
        runtime.respond_breakpoint(&hit.id, decision).unwrap();
        assert!(
            runtime
                .respond_breakpoint(&hit.id, BreakpointDecision::Forward)
                .is_err()
        );
    };
    let (response, ()) = tokio::join!(sender.send_request(req), pass);
    let response = response.unwrap();
    assert_eq!(response.headers().contains_key("x-probe"), rewrite);
    if matches!(action, Policy::Edit | Policy::Replace) {
        assert_eq!(response.headers()["content-length"], "6");
        assert!(!response.headers().contains_key("transfer-encoding"));
    }
    assert_eq!(
        response.status().as_u16(),
        if action == Policy::Abort { 502 } else { 200 }
    );
    let received = response.into_body().collect().await.unwrap().to_bytes();
    let record = records.recv().await.unwrap();
    let timing = record.timing.network.as_ref().unwrap();
    assert_eq!(timing.response_pause.is_some(), !rewrite);
    let result = record.response.unwrap();
    runtime.shutdown();
    // Immediate replacements and aborts can close the upstream socket early.
    if let Err(error) = origin_task.await.unwrap() {
        assert!(matches!(action, Policy::Replace | Policy::Abort), "{error}");
    }
    let payload = match action {
        Policy::Edit | Policy::Replace => bytes::Bytes::from_static(b"edited"),
        Policy::Abort => bytes::Bytes::from_static(b"Response aborted by breakpoint"),
        _ => payload,
    };
    assert!(received == payload);
    let size = payload.len();
    if size > proxy::MAX_BUFFERED_BODY_BYTES {
        assert!(result.body_omitted && result.body.is_none());
        return;
    }
    let body = result.body.unwrap();
    let cap = proxy::MAX_BODY_CAPTURE_SIZE;
    assert_eq!((body.size, body.truncated), (size, size > cap));
    let prefix = match body.content {
        BodyContent::Text(t) => t.into_bytes(),
        BodyContent::Base64(b) => STANDARD.decode(b).unwrap(),
        BodyContent::Binary(b) => b,
        BodyContent::Empty => vec![],
    };
    assert!(prefix == payload[..size.min(cap)]);
}

#[tokio::test]
async fn timing_separates_first_read_headers_slow_body_reuse_and_failure() {
    ensure_crypto_provider();
    let origin = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = origin.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (mut stream, _) = origin.accept().await.unwrap();
        // Keep the three small writes separate on reused sockets. Otherwise
        // Nagle can hold the headers until the delayed ACK for the status line,
        // shifting part of the intended body delay into the header interval.
        stream.set_nodelay(true).unwrap();
        for _ in 0..2 {
            let mut buffer = [0; 1024];
            assert!(stream.read(&mut buffer).await.unwrap() > 0);
            tokio::time::sleep(Duration::from_millis(20)).await;
            stream.write_all(b"HTTP/1.1 200 OK\r\n").await.unwrap();
            tokio::time::sleep(Duration::from_millis(25)).await;
            stream
                .write_all(b"Content-Length: 4\r\nServer-Timing: cache;dur=2.5\r\n\r\nAB")
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(30)).await;
            stream.write_all(b"CD").await.unwrap();
        }
    });
    let proxy = ephemeral_port().await;
    let (runtime, mut rx) = start_test_proxy(proxy).await;
    let addr = ([127, 0, 0, 1], proxy).into();
    for reused in [false, true] {
        let (_, body) = timeout(
            Duration::from_secs(3),
            send_via_proxy(addr, &format!("http://localhost:{port}/")),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(body, "ABCD");
        let record = rx.recv().await.unwrap();
        let n = record.timing.network.as_ref().unwrap();
        eprintln!("HTTP/1 {n:?}");
        let json = proxy::har::export_har(&[&record]).unwrap();
        let har: serde_json::Value = serde_json::from_str(&json).unwrap();
        let timings = &har["log"]["entries"][0]["timings"];
        assert!(timings["wait"].as_f64().unwrap() >= 18.);
        assert!(!json.contains("addresses_truncated"));
        assert!(
            proxy::har::import_har(&json).unwrap()[0]
                .timing
                .network
                .is_none()
        );
        assert_eq!(n.reused, Some(reused));
        assert_eq!(n.dns.is_some(), !reused);
        assert_eq!(n.tcp.is_some(), !reused);
        assert_eq!(n.peer.unwrap().to_string(), "127.0.0.1");
        assert_eq!(n.addresses.is_empty(), reused);
        assert!(n.send.is_some());
        let wait = n.wait.unwrap();
        assert!(wait.duration().unwrap() >= 18_000);
        assert!(n.headers.unwrap().end >= wait.end + 20_000);
        assert!(n.download.unwrap().duration().unwrap() >= 25_000);
        assert_eq!(n.download_bytes, Some(4));
        assert_eq!(n.server, vec![("cache".into(), 2.5)]);
        let dir = tempfile::tempdir().unwrap();
        let storage = proxy::TrafficStorage::new(proxy::StorageConfig {
            enabled: true,
            storage_path: dir.path().to_owned(),
            ..Default::default()
        })
        .await
        .unwrap();
        storage.save(&record).await.unwrap();
        assert_eq!(
            storage
                .get(&record.id)
                .await
                .unwrap()
                .unwrap()
                .timing
                .network
                .unwrap()
                .wait,
            Some(wait)
        );
    }
    server.await.unwrap();
    let _response = send_via_proxy(addr, &format!("http://127.0.0.1:{port}/"))
        .await
        .unwrap();
    let n = rx.recv().await.unwrap().timing.network.unwrap();
    assert!(n.dns.is_none() && n.wait.is_none() && n.tcp.is_some());
    assert_eq!(n.failure, Some(proxy::timing::Failure::Tcp));
    runtime.shutdown();
}

#[tokio::test]
async fn gzip_and_conditional_304_measure_transferred_body_only() {
    ensure_crypto_provider();
    // gzip("sample" repeated 4096 times). Compare every transferred byte.
    const GZIP: &[u8] = &[
        31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 237, 196, 161, 9, 0, 0, 8, 0, 176, 91, 13, 54, 5, 193,
        255, 193, 35, 172, 91, 216, 70, 79, 229, 218, 182, 109, 219, 182, 109, 219, 182, 109, 219,
        182, 109, 219, 182, 109, 219, 182, 109, 219, 182, 109, 219, 182, 109, 219, 182, 109, 219,
        182, 109, 219, 182, 109, 219, 182, 237, 199, 7, 218, 15, 42, 151, 0, 96, 0, 0,
    ];
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        for conditional in [false, true] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0; 4096];
            let n = socket.read(&mut buf).await.unwrap();
            let request = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
            assert_eq!(request.contains("if-none-match"), conditional);
            let status = if conditional {
                "304 Not Modified"
            } else {
                "200 OK"
            };
            socket.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Encoding: gzip\r\nETag: \"v1\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",GZIP.len()).as_bytes()).await.unwrap();
            if !conditional {
                socket.write_all(GZIP).await.unwrap();
            }
        }
    });
    let port = ephemeral_port().await;
    let (runtime, mut rx) = start_test_proxy(port).await;
    for conditional in [false, true] {
        let mut client = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let header = if conditional {
            "If-None-Match: \"v1\"\r\n"
        } else {
            ""
        };
        client.write_all(format!("GET http://{origin}/sample HTTP/1.1\r\nHost: {origin}\r\n{header}Connection: close\r\n\r\n").as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        timeout(Duration::from_secs(3), client.read_to_end(&mut buf))
            .await
            .unwrap()
            .unwrap();
        let body = &buf[buf.windows(4).position(|v| v == b"\r\n\r\n").unwrap() + 4..];
        assert_eq!(body, if conditional { &[][..] } else { GZIP });
        let r = timeout(Duration::from_secs(2), rx.recv())
            .await
            .unwrap()
            .unwrap();
        let n = r.timing.network.as_ref().unwrap();
        assert_eq!(n.download_bytes, Some(body.len() as u64));
        assert_eq!(n.revalidated, conditional);
        assert_eq!(n.encoded, !conditional);
        if conditional {
            assert!(n.download.is_none());
        }
    }
    server.await.unwrap();
    runtime.shutdown();
}
