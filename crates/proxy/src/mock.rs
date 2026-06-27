use std::collections::HashMap;
use std::net::SocketAddr;

use crate::record::{BodyRecord, RequestRecord, ResponseRecord, TrafficRecord};

pub fn create_mock_traffic_records() -> Vec<TrafficRecord> {
    let client = SocketAddr::from(([192, 168, 1, 100], 54321));
    let server = SocketAddr::from(([127, 0, 0, 1], 8080));
    let mut records = Vec::new();

    // -- example.com (4 records) --
    records.push(make_record_with_phases(
        "GET",
        "https://example.com/",
        200,
        "text/html",
        "<html><body><h1>Hello via HTTP/3!</h1></body></html>",
        "HTTP/3.0",
        true,
        Some(45),
        &["h3", "quic"],
        client,
        server,
        Some(8),
        Some(35),
        None,
    ));
    records.push(make_record_with_phases(
        "GET",
        "https://example.com/about",
        200,
        "text/html",
        "<html><body><h2>About Us</h2><p>Qianlier proxy tool.</p></body></html>",
        "HTTP/2.0",
        true,
        Some(62),
        &[],
        client,
        server,
        Some(12),
        Some(48),
        None,
    ));
    records.push(make_record(
        "GET",
        "https://example.com/contact",
        301,
        "text/plain",
        "",
        "HTTP/2.0",
        true,
        Some(12),
        &[],
        client,
        server,
    ));
    records.push(make_record_with_phases(
        "POST",
        "https://example.com/login",
        200,
        "application/json",
        r#"{"token":"eyJhbGciOiJIUzI1NiIs...","expires":"3600"}"#,
        "HTTP/1.1",
        true,
        Some(210),
        &[],
        client,
        server,
        Some(25),
        Some(180),
        None,
    ));

    // -- api.example.com (5 records) --
    records.push(make_record_with_phases(
        "GET", "https://api.example.com/users", 200, "application/json",
        r#"{"users":[{"id":1,"name":"Alice","email":"alice@test.com"},{"id":2,"name":"Bob","email":"bob@test.com"}],"total":2}"#,
        "HTTP/2.0", true, Some(120), &[],
        client, server,
        Some(15),
        Some(95),
        None,
    ));
    records.push(make_record_with_phases(
        "GET",
        "https://api.example.com/users?page=2&limit=20",
        200,
        "application/json",
        r#"{"users":[{"id":21,"name":"Charlie"}],"total":21,"page":2}"#,
        "HTTP/2.0",
        true,
        Some(95),
        &[],
        client,
        server,
        Some(10),
        Some(70),
        None,
    ));
    records.push(make_record_with_phases(
        "POST",
        "https://api.example.com/users",
        201,
        "application/json",
        r#"{"id":42,"name":"NewUser","status":"created"}"#,
        "HTTP/2.0",
        true,
        Some(230),
        &[],
        client,
        server,
        Some(30),
        Some(200),
        None,
    ));
    records.push(make_record(
        "DELETE",
        "https://api.example.com/users/5",
        204,
        "text/plain",
        "",
        "HTTP/1.1",
        true,
        Some(88),
        &[],
        client,
        server,
    ));
    records.push(make_record(
        "POST",
        "https://api.example.com/data",
        422,
        "application/json",
        r#"{"error":"Validation failed","fields":[{"name":"email","message":"Invalid format"}]}"#,
        "HTTP/2.0",
        true,
        Some(180),
        &["error"],
        client,
        server,
    ));

    // -- cdn.example.com (3 records) --
    records.push(make_record(
        "GET",
        "https://cdn.example.com/static/logo.png",
        304,
        "image/png",
        "",
        "HTTP/2.0",
        true,
        Some(5),
        &["cache-hit"],
        client,
        server,
    ));
    records.push(make_record(
        "GET", "https://cdn.example.com/static/style.css", 200, "text/css",
        "body{margin:0;padding:0;font-family:sans-serif}.header{background:#333;color:#fff}.content{padding:20px}.footer{text-align:center}",
        "HTTP/2.0", true, Some(18), &[],
        client, server,
    ));
    records.push(make_record(
        "GET",
        "https://cdn.example.com/static/app.js",
        200,
        "application/javascript",
        "app.js loaded",
        "HTTP/2.0",
        true,
        Some(22),
        &["cache-hit"],
        client,
        server,
    ));

    // -- shop.example.com (3 records) --
    records.push(make_record_with_phases(
        "GET", "https://shop.example.com/products", 200, "application/json",
        r#"{"products":[{"id":"p1","name":"Widget","price":9.99},{"id":"p2","name":"Gadget","price":19.99}]}"#,
        "HTTP/1.1", true, Some(145), &[],
        client, server,
        Some(20),
        Some(120),
        None,
    ));
    records.push(make_record_with_phases(
        "GET",
        "https://shop.example.com/products/p1",
        200,
        "application/json",
        r#"{"id":"p1","name":"Widget","price":9.99,"stock":42,"description":"A useful widget"}"#,
        "HTTP/1.1",
        true,
        Some(110),
        &[],
        client,
        server,
        Some(18),
        Some(90),
        None,
    ));
    records.push(make_record(
        "POST",
        "https://shop.example.com/cart",
        200,
        "application/json",
        r#"{"cart_id":"c123","items":1,"total":9.99}"#,
        "HTTP/1.1",
        true,
        Some(195),
        &[],
        client,
        server,
    ));

    // -- backend.local (3 records, internal) --
    records.push(make_record(
        "GET",
        "http://backend.local:3000/health",
        200,
        "application/json",
        r#"{"status":"ok","uptime":86400,"version":"1.2.3"}"#,
        "HTTP/1.1",
        false,
        Some(8),
        &["internal"],
        client,
        server,
    ));
    records.push(make_record(
        "POST",
        "http://backend.local:3000/api/job",
        202,
        "application/json",
        r#"{"job_id":"j456","status":"accepted","eta":30}"#,
        "HTTP/1.1",
        false,
        Some(55),
        &["lb-upstream-1", "round-robin"],
        client,
        server,
    ));
    records.push(make_record(
        "GET", "http://backend.local:3000/metrics", 200, "text/plain",
        "http_requests_total{method=\"GET\",status=\"200\"} 1234\nhttp_requests_total{method=\"POST\",status=\"200\"} 567",
        "HTTP/1.1", false, Some(15), &["internal", "lb-upstream-2"],
        client, server,
    ));

    // -- search.example.com (2 records) --
    records.push(make_record_with_phases(
        "GET", "https://search.example.com/query?q=rust+proxy", 200, "application/json",
        r#"{"results":[{"title":"Rust Proxy Guide","url":"https://docs.rs"},{"title":"Building a Proxy in Rust","url":"https://example.com"}],"took_ms":42}"#,
        "HTTP/1.1", true, Some(95), &[],
        client, server,
        Some(12),
        Some(80),
        None,
    ));
    records.push(make_record_with_phases(
        "GET",
        "https://search.example.com/query?q=golang+gin",
        200,
        "application/json",
        r#"{"results":[{"title":"Gin Web Framework","url":"https://gin-gonic.com"}],"took_ms":38}"#,
        "HTTP/1.1",
        true,
        Some(72),
        &[],
        client,
        server,
        Some(10),
        Some(55),
        None,
    ));

    // -- blocked / error requests (3 records) --
    records.push(make_record(
        "GET",
        "https://blocked.ads.com/tracker.js",
        403,
        "application/json",
        r#"{"error":"Request blocked by proxy rules","status":403}"#,
        "HTTP/1.1",
        true,
        Some(1),
        &["blocked", "filter-matched"],
        client,
        server,
    ));
    records.push(make_record(
        "GET",
        "https://malware.evil.com/payload.exe",
        403,
        "application/json",
        r#"{"error":"Request blocked by proxy rules","status":403}"#,
        "HTTP/1.1",
        true,
        Some(1),
        &["blocked", "filter-matched"],
        client,
        server,
    ));
    records.push(make_record(
        "GET",
        "https://api.example.com/nonexistent",
        404,
        "application/json",
        r#"{"error":"Not Found","path":"/nonexistent"}"#,
        "HTTP/2.0",
        true,
        Some(35),
        &["error"],
        client,
        server,
    ));

    // -- WebSocket and others (2 records) --
    records.push(make_record_with_phases(
        "GET",
        "wss://ws.example.com/chat",
        101,
        "text/plain",
        "",
        "HTTP/1.1",
        true,
        Some(80),
        &["websocket"],
        client,
        server,
        Some(15),
        Some(60),
        None,
    ));
    records.push(make_record(
        "GET", "https://example.com/form", 200, "text/html",
        r#"<html><body><form method="POST" action="/submit"><input name="email" type="text"/><input name="password" type="password"/><button type="submit">Login</button></form></body></html>"#,
        "HTTP/1.1", true, Some(48), &[],
        client, server,
    ));

    // -- body format fixtures backed by equivalent public httpbingo endpoints --
    records.push(make_record(
        "GET",
        "https://httpbingo.org/json",
        200,
        "application/json; charset=utf-8",
        r#"{"slideshow":{"author":"Qianlier","title":"Body format fixture","slides":[{"type":"all","title":"JSON sample"}]}}"#,
        "HTTP/2.0",
        true,
        Some(54),
        &["test-fixture", "sample-json"],
        client,
        server,
    ));
    records.push(make_record(
        "GET",
        "https://httpbingo.org/xml",
        200,
        "application/xml",
        r#"<?xml version="1.0" encoding="UTF-8"?><slideshow><title>XML sample</title><slide type="all"><item>Qianlier</item></slide></slideshow>"#,
        "HTTP/2.0",
        true,
        Some(61),
        &["test-fixture", "sample-xml"],
        client,
        server,
    ));
    records.push(make_binary_record(
        "https://httpbingo.org/image/png",
        "image/png",
        &PNG_1X1,
        Some(72),
        &["test-fixture", "sample-image"],
        client,
        server,
    ));
    records.push(make_record(
        "GET",
        "https://httpbingo.org/robots.txt",
        200,
        "text/plain; charset=utf-8",
        "User-agent: *\nDisallow: /deny\n",
        "HTTP/2.0",
        true,
        Some(39),
        &["test-fixture", "sample-text"],
        client,
        server,
    ));
    records.push(make_binary_record(
        "https://httpbingo.org/bytes/64?seed=42",
        "application/octet-stream",
        &BINARY_SAMPLE,
        Some(68),
        &["test-fixture", "sample-binary"],
        client,
        server,
    ));

    records
}

const PNG_1X1: [u8; 68] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x04, 0x00, 0x00, 0x00, 0xb5, 0x1c, 0x0c,
    0x02, 0x00, 0x00, 0x00, 0x0b, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64, 0xf8, 0x0f, 0x00,
    0x01, 0x05, 0x01, 0x01, 0x27, 0x18, 0xe3, 0x66, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44,
    0xae, 0x42, 0x60, 0x82,
];

const BINARY_SAMPLE: [u8; 32] = [
    0x00, 0xff, 0x10, 0x80, 0x51, 0x4c, 0x52, 0x00, 0xde, 0xad, 0xbe, 0xef, 0x01, 0x02, 0x03, 0x04,
    0x7f, 0x81, 0xfe, 0x20, 0x00, 0x99, 0xaa, 0x55, 0x13, 0x37, 0xc0, 0xde, 0xfa, 0xce, 0xb0, 0x0c,
];

fn make_record(
    method: &str,
    uri: &str,
    status: u16,
    content_type: &str,
    body_text: &str,
    http_version: &str,
    tls: bool,
    duration_ms: Option<u64>,
    tags: &[&str],
    client: SocketAddr,
    server: SocketAddr,
) -> TrafficRecord {
    make_record_with_phases(
        method,
        uri,
        status,
        content_type,
        body_text,
        http_version,
        tls,
        duration_ms,
        tags,
        client,
        server,
        None,
        None,
        None,
    )
}

fn make_binary_record(
    uri: &str,
    content_type: &str,
    body: &[u8],
    duration_ms: Option<u64>,
    tags: &[&str],
    client: SocketAddr,
    server: SocketAddr,
) -> TrafficRecord {
    let mut record = make_record(
        "GET",
        uri,
        200,
        content_type,
        "",
        "HTTP/2.0",
        true,
        duration_ms,
        tags,
        client,
        server,
    );
    if let Some(response) = record.response.as_mut() {
        response.body = Some(BodyRecord::new_base64(body, false));
        response.content_length = Some(body.len() as u64);
    }
    record
}

fn make_record_with_phases(
    method: &str,
    uri: &str,
    status: u16,
    content_type: &str,
    body_text: &str,
    http_version: &str,
    tls: bool,
    duration_ms: Option<u64>,
    tags: &[&str],
    client: SocketAddr,
    server: SocketAddr,
    request_offset_ms: Option<u64>,
    response_offset_ms: Option<u64>,
    _connect_offset_ms: Option<u64>,
) -> TrafficRecord {
    let port = if uri.starts_with("https") || uri.starts_with("wss") {
        443
    } else {
        80
    };
    let host = extract_host(uri);
    let path = extract_path_and_query(uri);

    let mut record = TrafficRecord::new(
        RequestRecord {
            method: method.to_string(),
            uri: uri.to_string(),
            scheme: Some(if tls { "https" } else { "http" }.to_string()),
            host: Some(host.clone()),
            path: path.clone(),
            query: None,
            headers: headers_from_pairs(&[
                ("Host", &format!("{host}:{port}")),
                ("User-Agent", "Qianlier/1.0"),
                ("Accept", "*/*"),
            ]),
            body: None,
            content_type: None,
            content_length: None,
        },
        client,
        server,
    );

    record.metadata.http_version = http_version.to_string();
    record.metadata.tls_enabled = tls;
    if tls {
        record.metadata.tls_version = Some("TLS 1.3".to_string());
    }
    for tag in tags {
        record.metadata.tags.push(tag.to_string());
    }

    let body_record = if body_text.is_empty() {
        BodyRecord::empty()
    } else if content_type.contains("json") {
        BodyRecord::new_text(body_text.to_string(), false)
    } else {
        BodyRecord::new_text(body_text.to_string(), false)
    };

    record.set_response(ResponseRecord {
        status_code: status,
        status_text: status_text(status).to_string(),
        headers: headers_from_pairs(&[
            ("Content-Type", content_type),
            ("Server", "qianlier-proxy"),
        ]),
        body: Some(body_record),
        content_type: Some(content_type.to_string()),
        content_length: Some(body_text.len() as u64),
    });

    record.timing.total_duration_ms = duration_ms;

    if let Some(dur) = duration_ms {
        let start = record.timing.start_time;
        let end = start + dur;
        record.timing.end_time = Some(end);

        if let Some(offset) = request_offset_ms {
            record.timing.request_time = Some(start + offset);
        }
        if let Some(offset) = response_offset_ms {
            record.timing.response_time = Some(start + offset);
        }
    }

    record
}

fn extract_host(uri: &str) -> String {
    uri.split("://")
        .nth(1)
        .and_then(|s| s.split('/').next())
        .map(|s| s.split(':').next().unwrap_or(s))
        .unwrap_or("unknown")
        .to_string()
}

fn extract_path_and_query(uri: &str) -> String {
    let after_proto = uri.split("://").nth(1).unwrap_or(uri);
    let after_host = after_proto
        .find('/')
        .map(|i| &after_proto[i..])
        .unwrap_or("/");
    after_host.to_string()
}

fn status_text(code: u16) -> &'static str {
    match code {
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        301 => "Moved Permanently",
        304 => "Not Modified",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        _ => "Unknown",
    }
}

fn headers_from_pairs(pairs: &[(&str, &str)]) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for (k, v) in pairs {
        map.entry(k.to_string()).or_default().push(v.to_string());
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mock_traffic_records_count() {
        let records = create_mock_traffic_records();
        assert!(records.len() >= 24);
    }

    #[test]
    fn test_h3_record_has_correct_version() {
        let records = create_mock_traffic_records();
        let h3 = records
            .iter()
            .find(|r| r.metadata.tags.contains(&"h3".to_string()));
        assert!(h3.is_some());
        assert_eq!(h3.unwrap().metadata.http_version, "HTTP/3.0");
    }

    #[test]
    fn test_blocked_record_has_403() {
        let records = create_mock_traffic_records();
        let blocked = records
            .iter()
            .find(|r| r.metadata.tags.contains(&"blocked".to_string()));
        assert!(blocked.is_some());
        assert_eq!(blocked.unwrap().response.as_ref().unwrap().status_code, 403);
    }

    #[test]
    fn test_cached_record_has_304() {
        let records = create_mock_traffic_records();
        let cached = records
            .iter()
            .find(|r| r.metadata.tags.contains(&"cache-hit".to_string()));
        assert!(cached.is_some());
        assert_eq!(cached.unwrap().response.as_ref().unwrap().status_code, 304);
    }

    #[test]
    fn test_multiple_hosts_present() {
        let records = create_mock_traffic_records();
        let hosts: std::collections::HashSet<&str> = records
            .iter()
            .filter_map(|r| r.request.host.as_deref())
            .collect();
        assert!(hosts.contains("example.com"));
        assert!(hosts.contains("api.example.com"));
        assert!(hosts.contains("cdn.example.com"));
        assert!(hosts.contains("shop.example.com"));
    }

    #[test]
    fn test_body_format_fixtures_have_non_empty_payloads() {
        let records = create_mock_traffic_records();
        for tag in [
            "sample-json",
            "sample-xml",
            "sample-image",
            "sample-text",
            "sample-binary",
        ] {
            let record = records
                .iter()
                .find(|record| record.metadata.tags.iter().any(|value| value == tag));
            let Some(response) = record.and_then(|record| record.response.as_ref()) else {
                panic!("missing response fixture for {tag}");
            };
            assert!(response.body.as_ref().is_some_and(|body| body.size > 0));
            assert!(response.content_length.is_some_and(|size| size > 0));
        }
    }
}
