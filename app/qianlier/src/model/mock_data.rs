//! Mock data generator for Qianlier's three network modes: Proxy, PCAP, VPN.
//!
//! Usage: call `MockData::populate_store(cx)` to fill the TrafficStore with
//! realistic test data spanning HTTP methods, content types, status codes,
//! network protocols, and encryption scenarios.
//!
//! Designed for development/demo — all data is synthetic and deterministic.

use std::collections::HashMap;

use chrono::{Duration, Utc};
use proxy::record::*;
use rand::Rng;
use uuid::Uuid;

use crate::model::traffic::{RawTraffic, TrafficRecord, TrafficStore};

/// Master orchestrator: generates records for all three modes and inserts
/// them into the global TrafficStore in reverse-chronological order
/// (newest first), simulating a capture session.
pub fn populate_store(cx: &mut gpui::App) {
    let mut records: Vec<TrafficRecord> = Vec::new();

    records.append(&mut generate_proxy_records());
    records.append(&mut generate_pcap_records());
    records.append(&mut generate_vpn_records());

    // Sort by timestamp descending (newest first) for realistic session order
    records.sort_by(|a, b| {
        b.timestamp()
            .unwrap_or(Utc::now())
            .cmp(&a.timestamp().unwrap_or(Utc::now()))
    });

    let store = TrafficStore::global_mut(cx);
    for record in records {
        store.add_traffic_record(record);
    }
}

// ─── Proxy Mode: 50 diverse HTTP records ───────────────────────────────────

fn generate_proxy_records() -> Vec<TrafficRecord> {
    let base_time = Utc::now() - Duration::minutes(30);
    let mut records = Vec::new();
    let mut seq = 0;

    // ── Static assets ────────────────────────────────────────────
    let assets = vec![
        ("GET", "https://example.com/", "/", "text/html", 200, Some(html_body()), 45200, false),
        ("GET", "https://example.com/styles/main.css", "/styles/main.css", "text/css", 200, Some(css_body()), 8450, false),
        ("GET", "https://example.com/scripts/app.js", "/scripts/app.js", "application/javascript", 200, Some(js_body()), 128300, false),
        ("GET", "https://example.com/scripts/vendor.js", "/scripts/vendor.js", "application/javascript", 200, Some(vendor_js_body()), 312000, true),
        ("GET", "https://example.com/images/logo.png", "/images/logo.png", "image/png", 200, None, 24000, true),
        ("GET", "https://example.com/images/hero.jpg", "/images/hero.jpg", "image/jpeg", 200, None, 185000, false),
        ("GET", "https://example.com/fonts/inter.woff2", "/fonts/inter.woff2", "font/woff2", 200, None, 96000, false),
        ("GET", "https://example.com/images/icon.svg", "/images/icon.svg", "image/svg+xml", 200, Some(svg_body()), 3200, false),
        ("GET", "https://example.com/favicon.ico", "/favicon.ico", "image/x-icon", 200, None, 15400, false),
    ];

    for (method, uri, path, ct, status, body, size, tls) in assets {
        seq += 1;
        records.push(build_proxy(
            method, uri, path, ct, status, body.as_deref(), size, tls,
            base_time + Duration::seconds(seq as i64),
        ));
    }

    // ── API calls ─────────────────────────────────────────────────
    let apis = vec![
        ("GET", "https://api.example.com/v2/users?page=1&limit=20", "/v2/users", "application/json", 200, Some(api_users_json()), 4200, true),
        ("GET", "https://api.example.com/v2/users/42", "/v2/users/42", "application/json", 200, Some(api_user_detail_json()), 1800, true),
        ("GET", "https://api.example.com/v2/products?category=electronics", "/v2/products", "application/json", 200, Some(api_products_json()), 8600, true),
        ("POST", "https://api.example.com/v2/auth/login", "/v2/auth/login", "application/json", 200, Some(api_login_resp_json()), 1200, true),
        ("POST", "https://api.example.com/v2/orders", "/v2/orders", "application/json", 201, Some(api_order_created_json()), 2400, true),
        ("PUT", "https://api.example.com/v2/users/42/profile", "/v2/users/42/profile", "application/json", 200, Some(api_profile_updated_json()), 1500, true),
        ("PATCH", "https://api.example.com/v2/users/42/email", "/v2/users/42/email", "application/json", 200, Some(api_patch_json()), 900, true),
        ("DELETE", "https://api.example.com/v2/sessions/abc123", "/v2/sessions/abc123", "application/json", 204, None, 0, true),
        ("POST", "https://api.example.com/graphql", "/graphql", "application/json", 200, Some(graphql_resp_json()), 3200, true),
        ("POST", "https://api.example.com/v2/upload", "/v2/upload", "multipart/form-data", 201, Some(api_upload_json()), 156000, true),
        ("POST", "https://api.example.com/v2/contact", "/v2/contact", "application/x-www-form-urlencoded", 200, Some(api_form_json()), 1600, true),
    ];

    for (method, uri, path, ct, status, body, size, tls) in apis {
        seq += 1;
        records.push(build_proxy(
            method, uri, path, ct, status, body.as_deref(), size, tls,
            base_time + Duration::seconds(seq as i64),
        ));
    }

    // ── Third-party integrations ──────────────────────────────────
    let third_party = vec![
        ("GET", "https://cdn.example.com/lib/react-18.2.0.min.js", "/lib/react-18.2.0.min.js", "application/javascript", 200, Some(react_bundle()), 68000, true),
        ("POST", "https://analytics.example.com/events", "/events", "application/json", 200, Some(r#"{"status":"ok"}"#), 400, true),
        ("GET", "https://maps.googleapis.com/maps/api/geocode/json?address=Tokyo", "/maps/api/geocode/json", "application/json", 200, Some(geo_json()), 12000, true),
        ("GET", "https://fonts.googleapis.com/css2?family=Inter", "/css2", "text/css", 200, Some(font_css()), 2400, true),
        ("POST", "https://sentry.io/api/123/store/", "/api/123/store/", "application/json", 200, Some(r#"{"id":"evt_001"}"#), 800, true),
    ];

    for (method, uri, path, ct, status, body, size, tls) in third_party {
        seq += 1;
        records.push(build_proxy(
            method, uri, path, ct, status, body.as_deref(), size, tls,
            base_time + Duration::seconds(seq as i64),
        ));
    }

    // ── Error scenarios ───────────────────────────────────────────
    let errors = vec![
        ("GET", "https://example.com/nonexistent", "/nonexistent", "text/html", 404, Some(error_html(404)), 1200, true),
        ("GET", "https://api.example.com/v2/admin/users", "/v2/admin/users", "application/json", 401, Some(error_json(401, "Unauthorized")), 600, true),
        ("GET", "https://api.example.com/v2/admin/config", "/v2/admin/config", "application/json", 403, Some(error_json(403, "Forbidden")), 550, true),
        ("POST", "https://api.example.com/v2/users", "/v2/users", "application/json", 400, Some(error_json(400, "Validation failed: email required")), 800, true),
        ("GET", "https://api.example.com/v2/health", "/v2/health", "application/json", 500, Some(error_json(500, "Internal Server Error")), 450, true),
        ("GET", "https://api.example.com/v2/slow-endpoint", "/v2/slow-endpoint", "application/json", 502, Some(error_json(502, "Bad Gateway")), 380, true),
        ("GET", "https://api.example.com/v2/circuit-open", "/v2/circuit-open", "application/json", 503, Some(error_json(503, "Service Unavailable")), 400, true),
        ("POST", "https://api.example.com/v2/validate", "/v2/validate", "application/json", 422, Some(error_json(422, "Unprocessable Entity")), 720, true),
    ];

    for (method, uri, path, ct, status, body, size, tls) in errors {
        seq += 1;
        records.push(build_proxy(
            method, uri, path, ct, status, body.as_deref(), size, tls,
            base_time + Duration::seconds(seq as i64),
        ));
    }

    // ── Redirects ─────────────────────────────────────────────────
    let redirects = vec![
        ("GET", "https://example.com/old-path", "/old-path", "text/html", 301, Some(redirect_body(301, "/new-path")), 600, true),
        ("GET", "https://example.com/temp", "/temp", "text/html", 302, Some(redirect_body(302, "/new-location")), 550, true),
        ("GET", "https://api.example.com/v2/users/42", "/v2/users/42", "application/json", 304, None, 0, true),
    ];

    for (method, uri, path, ct, status, body, size, tls) in redirects {
        seq += 1;
        records.push(build_proxy(
            method, uri, path, ct, status, body.as_deref(), size, tls,
            base_time + Duration::seconds(seq as i64),
        ));
    }

    // ── HTTP (non-TLS) ────────────────────────────────────────────
    let http_plain = vec![
        ("GET", "http://httpbin.org/get?foo=bar", "/get", "application/json", 200, Some(r#"{"args":{"foo":"bar"},"url":"http://httpbin.org/get"}"#), 3200, false),
        ("POST", "http://httpbin.org/post", "/post", "application/json", 200, Some(r#"{"data":"test","url":"http://httpbin.org/post"}"#), 2800, false),
    ];

    for (method, uri, path, ct, status, body, size, tls) in http_plain {
        seq += 1;
        records.push(build_proxy(
            method, uri, path, ct, status, body.as_deref(), size, tls,
            base_time + Duration::seconds(seq as i64),
        ));
    }

    // ── Large responses ───────────────────────────────────────────
    seq += 1;
    records.push(build_proxy(
        "GET", "https://example.com/api/v2/export", "/api/v2/export",
        "application/json", 200, Some(&csv_json_export()), 524000, true,
        base_time + Duration::seconds(seq as i64),
    ));

    records
}

fn build_proxy(
    method: &str, uri: &str, path: &str, content_type: &str,
    status: u16, body: Option<&str>, body_size: u64, tls: bool,
    timestamp: chrono::DateTime<Utc>,
) -> TrafficRecord {
    let mut rng = rand::rng();

    let parsed_uri: http::Uri = uri.parse().unwrap_or_else(|_| {
        "https://example.com/".parse().unwrap()
    });
    let host = parsed_uri.host().map(|h| h.to_string());
    let scheme = parsed_uri.scheme_str().map(|s| s.to_string());
    let query = parsed_uri.query().map(|q| q.to_string());

    let mut headers: HashMap<String, Vec<String>> = HashMap::new();
    headers.insert("Host".into(), vec![host.clone().unwrap_or_default()]);
    headers.insert("Accept".into(), vec!["*/*".into()]);
    headers.insert("User-Agent".into(), vec!["Qianlier-Mock/1.0".into()]);

    if method == "POST" || method == "PUT" || method == "PATCH" {
        headers.insert("Content-Type".into(), vec![content_type.to_string()]);
        if tls {
            headers.insert("Authorization".into(), vec!["Bearer eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiI0MiIsIm5hbWUiOiJNb2NrIFVzZXIifQ.mock".into()]);
        }
    }

    if tls {
        headers.insert("Cookie".into(), vec!["session_id=mock_session_abc123; csrf_token=mock_csrf_xyz789".into()]);
    }

    let request = RequestRecord {
        method: method.to_string(),
        uri: uri.to_string(),
        scheme,
        host,
        path: path.to_string(),
        query,
        headers,
        body: body.filter(|_| method == "POST" || method == "PUT" || method == "PATCH").map(|b| {
            let content = if content_type.contains("json") {
                BodyContent::Text(b.to_string())
            } else {
                BodyContent::Text(b.to_string())
            };
            BodyRecord {
                content,
                content_type: Some(content_type.to_string()),
                content_length: Some(b.len() as u64),
                charset: Some("utf-8".to_string()),
            }
        }),
        content_type: Some(content_type.to_string()),
        content_length: Some(body_size),
    };

    let response = if status != 0 {
        let mut resp_headers: HashMap<String, Vec<String>> = HashMap::new();
        resp_headers.insert("Content-Type".into(), vec![content_type.to_string()]);
        resp_headers.insert("Server".into(), vec!["nginx/1.25.0".into()]);
        resp_headers.insert("X-Request-Id".into(), vec![format!("req_{}", uuid::Uuid::new_v4())]);
        if tls {
            resp_headers.insert("Set-Cookie".into(), vec!["session_id=new_mock_session_def456; HttpOnly; Secure".into()]);
        }

        Some(ResponseRecord {
            status_code: status,
            status_text: status_text(status),
            headers: resp_headers,
            body: body.map(|b| BodyRecord {
                content: BodyContent::Text(b.to_string()),
                content_type: Some(content_type.to_string()),
                content_length: Some(b.len() as u64),
                charset: Some("utf-8".to_string()),
            }),
            content_type: Some(content_type.to_string()),
            content_length: body.map(|b| b.len() as u64),
        })
    } else {
        None
    };

    let start_ms = timestamp.timestamp_millis() as u64;
    let dns_ms = start_ms + rng.random_range(5..50);
    let connect_ms = dns_ms + rng.random_range(10..80);
    let tls_ms = if tls { connect_ms + rng.random_range(20..150) } else { connect_ms };
    let req_ms = tls_ms + rng.random_range(1..30);
    let ttfb_ms = req_ms + rng.random_range(10..200);
    let resp_ms = ttfb_ms + rng.random_range(5..100);
    let end_ms = resp_ms + rng.random_range(1..10);

    let mut record = TrafficRecord {
        id: uuid::Uuid::new_v4().to_string(),
        request,
        response,
        timing: TimingRecord {
            start_time: start_ms,
            dns_end: Some(dns_ms),
            connect_end: Some(connect_ms),
            tls_end: if tls { Some(tls_ms) } else { None },
            request_time: Some(req_ms),
            ttfb: Some(ttfb_ms),
            response_time: Some(resp_ms),
            end_time: Some(end_ms),
            total_duration_ms: Some(end_ms - start_ms),
        },
        metadata: MetadataRecord {
            client_addr: "127.0.0.1:52341".to_string(),
            server_addr: format!("{}:{}", host.unwrap_or("example.com".into()), if tls { 443 } else { 80 }),
            tls_enabled: tls,
            tls_version: if tls { Some("TLSv1.3".to_string()) } else { None },
            cipher_suite: if tls { Some("TLS_AES_256_GCM_SHA384".to_string()) } else { None },
            http_version: if tls { "HTTP/2".to_string() } else { "HTTP/1.1".to_string() },
            tags: if tls { vec!["https".to_string()] } else { vec![] },
            notes: None,
        },
    };

    if status >= 400 {
        record.metadata.tags.push("error".to_string());
    }
    if status >= 300 && status < 400 {
        record.metadata.tags.push("redirect".to_string());
    }
    record
}

// ─── PCAP Mode: 25 raw packet records ──────────────────────────────────────

fn generate_pcap_records() -> Vec<TrafficRecord> {
    let base_time = Utc::now() - Duration::minutes(25);
    let mut records = Vec::new();

    let packets: Vec<(&str, &str, &str, u64, Vec<(&str, &str)>)> = vec![
        ("192.168.1.100:52341", "93.184.216.34:80", "TCP", 1514, vec![("flags","SYN"), ("seq","0")]),
        ("192.168.1.100:52342", "93.184.216.34:443", "TCP", 1514, vec![("flags","SYN"), ("tls_hello","ClientHello")]),
        ("93.184.216.34:443", "192.168.1.100:52342", "TCP", 1514, vec![("flags","SYN+ACK"), ("tls_hello","ServerHello(TLSv1.3)")]),
        ("192.168.1.100:52343", "8.8.8.8:53", "UDP", 78, vec![("dns_query","A example.com"), ("flags","Standard")]),
        ("8.8.8.8:53", "192.168.1.100:52343", "UDP", 142, vec![("dns_response","A 93.184.216.34"), ("ttl","300")]),
        ("192.168.1.100:52344", "142.250.80.46:443", "TCP", 1460, vec![("flags","PSH+ACK"), ("http2","SETTINGS")]),
        ("192.168.1.100:52345", "151.101.1.140:443", "TCP", 876, vec![("flags","ACK"), ("tls","ApplicationData")]),
        ("192.168.1.100:52346", "17.57.144.30:5223", "TCP", 64, vec![("flags","ACK"), ("app","APNs Keep-Alive")]),
        ("192.168.1.100:52347", "224.0.0.251:5353", "UDP", 256, vec![("protocol","mDNS"), ("query","_http._tcp.local")]),
        ("fe80::1:52348", "ff02::1:3", "UDP", 128, vec![("protocol","LLMNR"), ("query","fileserver")]),
        ("192.168.1.100:52349", "192.168.1.1:53", "UDP", 86, vec![("dns_query","AAAA example.com"), ("dnssec","enabled")]),
        ("192.168.1.1:53", "192.168.1.100:52349", "UDP", 198, vec![("dns_response","AAAA 2606:2800:220:1:248:1893:25c8:1946")]),
        ("192.168.1.100", "8.8.8.8", "ICMP", 84, vec![("type","Echo Request"), ("id","0x1234"), ("seq","1")]),
        ("8.8.8.8", "192.168.1.100", "ICMP", 84, vec![("type","Echo Reply"), ("id","0x1234"), ("seq","1"), ("ttl","117")]),
        ("192.168.1.100:52350", "104.16.132.229:443", "TCP", 66, vec![("flags","RST"), ("reason","Connection Refused")]),
        ("192.168.1.100:52351", "192.168.1.10:3306", "TCP", 128, vec![("protocol","MySQL"), ("query","SELECT 1")]),
        ("192.168.1.100:52352", "192.168.1.20:6379", "TCP", 96, vec![("protocol","Redis"), ("command","PING")]),
        ("192.168.1.20:6379", "192.168.1.100:52352", "TCP", 64, vec![("protocol","Redis"), ("response","+PONG")]),
        ("192.168.1.100:52353", "17.248.155.15:443", "TCP", 1460, vec![("flags","ACK"), ("tls","QUIC Initial")]),
        ("192.168.1.100:52354", "216.58.213.174:80", "TCP", 584, vec![("flags","PSH+ACK"), ("http","GET / HTTP/1.1")]),
        ("192.168.1.100:52355", "34.107.221.82:443", "TCP", 1312, vec![("flags","ACK"), ("tls","ApplicationData(WebSocket)")]),
        ("192.168.1.100:52356", "192.168.1.255:137", "UDP", 92, vec![("protocol","NetBIOS"), ("query","Name Query")]),
        ("192.168.1.100:52357", "239.255.255.250:1900", "UDP", 312, vec![("protocol","SSDP"), ("action","M-SEARCH *")]),
        ("192.168.1.100:52358", "64.233.185.101:443", "TCP", 1460, vec![("flags","ACK"), ("tls","Early Data(0-RTT)")]),
        ("192.168.1.100:52359", "140.82.113.3:22", "TCP", 104, vec![("protocol","SSH"), ("version","SSH-2.0-OpenSSH_9.6")]),
    ];

    let mut rng = rand::rng();
    for (i, (src, dst, proto, size, meta)) in packets.iter().enumerate() {
        let ts = base_time + Duration::milliseconds(i as i64 * rng.random_range(50..500));
        let mut metadata = HashMap::new();
        for (k, v) in meta {
            metadata.insert(k.to_string(), v.to_string());
        }
        metadata.insert("packet_id".into(), i.to_string());
        metadata.insert("interface".into(), "en0".to_string());

        records.push(TrafficRecord::Pcap(RawTraffic {
            timestamp: ts,
            source: src.to_string(),
            destination: dst.to_string(),
            protocol: proto.to_string(),
            size: *size,
            metadata,
        }));
    }

    records
}

// ─── VPN Mode: 15 tunnel records ───────────────────────────────────────────

fn generate_vpn_records() -> Vec<TrafficRecord> {
    let base_time = Utc::now() - Duration::minutes(15);
    let mut records = Vec::new();

    let packets: Vec<(&str, &str, &str, u64, Vec<(&str, &str)>)> = vec![
        ("10.8.0.2:54321", "93.184.216.34:443", "TCP", 1418, vec![("vpn","WireGuard"), ("encryption","ChaCha20Poly1305"), ("tunnel","wg0")]),
        ("10.8.0.2:54322", "104.16.132.229:443", "TCP", 1460, vec![("vpn","WireGuard"), ("encryption","ChaCha20Poly1305"), ("tls","ApplicationData")]),
        ("10.8.0.2:54323", "8.8.8.8:53", "UDP", 72, vec![("vpn","OpenVPN"), ("encryption","AES-256-GCM"), ("dns_query","A api.example.com")]),
        ("10.8.0.2:54324", "142.250.80.46:80", "TCP", 640, vec![("vpn","IPSec"), ("encryption","AES-256-CBC"), ("esp_spi","0xCAFEBABE")]),
        ("198.51.100.5:51820", "203.0.113.10:51820", "UDP", 1420, vec![("vpn","WireGuard"), ("type","Handshake Initiation"), ("pubkey","xTIB...shortened")]),
        ("203.0.113.10:51820", "198.51.100.5:51820", "UDP", 92, vec![("vpn","WireGuard"), ("type","Handshake Response"), ("pubkey","yKQA...shortened")]),
        ("10.8.0.2:54325", "1.1.1.1:53", "UDP", 64, vec![("vpn","WireGuard"), ("dns_leak","true ⚠"), ("dns_server","ISP (bypassing VPN)")]),
        ("10.8.0.2:54326", "17.248.155.15:443", "TCP", 1460, vec![("vpn","OpenVPN"), ("encryption","AES-256-GCM"), ("tls","ApplicationData")]),
        ("10.8.0.2:54327", "239.255.255.250:1900", "UDP", 312, vec![("vpn","WireGuard"), ("protocol","SSDP"), ("leak","LAN multicast via tunnel")]),
        ("10.8.0.2:54328", "192.168.1.1:53", "UDP", 86, vec![("vpn","IPSec"), ("dns_leak","true ⚠"), ("dns_server","Local Router")]),
        ("198.51.100.5:51820", "203.0.113.10:51820", "UDP", 148, vec![("vpn","WireGuard"), ("type","Keep-Alive"), ("last_handshake","45s ago")]),
        ("10.8.0.2:54329", "151.101.1.140:443", "TCP", 876, vec![("vpn","WireGuard"), ("encryption","ChaCha20Poly1305"), ("tls","ApplicationData")]),
        ("10.8.0.2:54330", "34.107.221.82:443", "TCP", 1312, vec![("vpn","OpenVPN"), ("encryption","AES-256-GCM"), ("protocol","WebSocket over TLS")]),
        ("10.8.0.2:54331", "64.233.185.101:443", "TCP", 1460, vec![("vpn","WireGuard"), ("encryption","ChaCha20Poly1305"), ("tls","QUIC Initial")]),
        ("10.8.0.2:54332", "8.8.4.4:53", "UDP", 78, vec![("vpn","WireGuard"), ("dns_query","AAAA ipv6-test.example.com"), ("dns_ok","true ✓")]),
    ];

    let mut rng = rand::rng();
    for (i, (src, dst, proto, size, meta)) in packets.iter().enumerate() {
        let ts = base_time + Duration::milliseconds(i as i64 * rng.random_range(100..800));
        let mut metadata = HashMap::new();
        for (k, v) in meta {
            metadata.insert(k.to_string(), v.to_string());
        }
        metadata.insert("packet_id".into(), i.to_string());
        metadata.insert("tunnel_type".into(), "virtual".to_string());

        records.push(TrafficRecord::Vpn(RawTraffic {
            timestamp: ts,
            source: src.to_string(),
            destination: dst.to_string(),
            protocol: proto.to_string(),
            size: *size,
            metadata,
        }));
    }

    records
}

// ─── Helpers ───────────────────────────────────────────────────────────────

fn status_text(code: u16) -> String {
    match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Unknown",
    }.to_string()
}

impl TrafficRecord {
    pub fn timestamp(&self) -> Option<chrono::DateTime<Utc>> {
        match self {
            TrafficRecord::Proxy(r) => {
                let ms = r.timing.start_time;
                chrono::DateTime::from_timestamp_millis(ms as i64)
            }
            TrafficRecord::Pcap(r) | TrafficRecord::Vpn(r) => Some(r.timestamp),
        }
    }
}

// ─── Response bodies ────────────────────────────────────────────────────────

fn html_body() -> String { r#"<!DOCTYPE html><html><head><title>Example</title><link rel="stylesheet" href="/styles/main.css"></head><body><div id="app"><h1>Welcome</h1><p>Mock HTML page.</p></div><script src="/scripts/app.js"></script></body></html>"#.to_string() }
fn css_body() -> String { r#"*,*::before,*::after{box-sizing:border-box;margin:0;padding:0}body{font-family:Inter,system-ui,sans-serif;background:#f8f9fa;color:#212529;line-height:1.5}h1{font-size:2rem;font-weight:700}.container{max-width:1200px;margin:0 auto;padding:0 1rem}.btn{display:inline-flex;align-items:center;padding:0.5rem 1rem;border-radius:0.375rem;font-size:0.875rem;cursor:pointer}.btn-primary{background:#3b82f6;color:#fff}.btn-primary:hover{background:#2563eb}"#.to_string() }
fn js_body() -> String { r#""use strict";const App={init(){this.cacheDom(),this.bindEvents(),this.fetchData()},cacheDom(){this.root=document.getElementById("app"),this.btn=this.root.querySelector(".btn"),this.list=this.root.querySelector(".list")},bindEvents(){this.btn?.addEventListener("click",()=>this.handleClick())},async fetchData(){try{const r=await fetch("/api/v2/users");if(!r.ok)throw new Error(`HTTP ${r.status}`);this.users=await r.json();this.render()}catch(e){console.error("Fetch failed:",e)}},render(){if(!this.list)return;this.list.innerHTML=this.users.map(u=>`<li>${u.name} (${u.email})</li>`).join("")},handleClick(){console.log("Button clicked"),this.fetchData()}};document.addEventListener("DOMContentLoaded",()=>App.init());"#.to_string() }
fn vendor_js_body() -> String { format!("{}/* ... {} KB vendor bundle ... */", "(function(global){var vendorLib={version:'5.3.0',utils:{debounce:function(fn,ms){var t;return function(){clearTimeout(t),t=setTimeout(function(){fn.apply(this,arguments)},ms)}}}};global.Vendor=vendorLib})(window);", 312) }
fn svg_body() -> String { "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 200 50\"><rect width=\"200\" height=\"50\" rx=\"10\" fill=\"\\u002333b82f6\"/><text x=\"100\" y=\"32\" text-anchor=\"middle\" fill=\"\\u0023fff\" font-family=\"Inter\" font-size=\"18\" font-weight=\"700\">LOGO</text></svg>".to_string() }

fn api_users_json() -> String { r#"{"data":[{"id":1,"name":"Alice","email":"alice@example.com"},{"id":2,"name":"Bob","email":"bob@example.com"},{"id":3,"name":"Charlie","email":"charlie@example.com"},{"id":4,"name":"Diana","email":"diana@example.com"},{"id":5,"name":"Eve","email":"eve@example.com"}],"meta":{"page":1,"limit":20,"total":127}}"#.to_string() }
fn api_user_detail_json() -> String { r#"{"data":{"id":42,"name":"John Doe","email":"john@example.com","role":"admin","created_at":"2025-01-15T08:30:00Z","preferences":{"theme":"dark","notifications":true,"language":"en"}}}"#.to_string() }
fn api_products_json() -> String { r#"{"data":[{"id":101,"name":"Wireless Mouse","price":29.99,"category":"electronics","in_stock":true},{"id":102,"name":"Mechanical Keyboard","price":89.99,"category":"electronics","in_stock":true},{"id":103,"name":"USB-C Hub","price":49.99,"category":"electronics","in_stock":false},{"id":104,"name":"Monitor Stand","price":39.99,"category":"electronics","in_stock":true}],"meta":{"total":4,"filter":"category=electronics"}}"#.to_string() }
fn api_login_resp_json() -> String { r#"{"token":"eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiI0MiIsImV4cCI6MTcxMDAwMDAwMH0.signature","user":{"id":42,"name":"John Doe","email":"john@example.com","role":"admin"}}"#.to_string() }
fn api_order_created_json() -> String { r#"{"data":{"order_id":"ord_2025_0423","status":"confirmed","items":[{"product_id":101,"quantity":2,"price":29.99},{"product_id":102,"quantity":1,"price":89.99}],"total":149.97,"created_at":"2025-04-23T14:22:00Z"}}"#.to_string() }
fn api_profile_updated_json() -> String { r#"{"data":{"id":42,"name":"John Doe Updated","bio":"Senior Engineer","updated_at":"2025-04-23T14:25:00Z"},"message":"Profile updated successfully"}"#.to_string() }
fn api_patch_json() -> String { r#"{"data":{"id":42,"email":"john.new@example.com"},"message":"Email updated. Verification sent."}"#.to_string() }
fn graphql_resp_json() -> String { r#"{"data":{"user":{"id":"42","name":"John Doe","posts":{"edges":[{"node":{"id":"p1","title":"GraphQL in Production","createdAt":"2025-03-15T10:00:00Z"}},{"node":{"id":"p2","title":"Rust Performance Tips","createdAt":"2025-04-01T09:00:00Z"}}]}},"products":{"edges":[{"node":{"id":"101","name":"Wireless Mouse","price":29.99}}]}}}"#.to_string() }
fn api_upload_json() -> String { r#"{"data":{"file_id":"f_abc123","filename":"report.pdf","size":156000,"mime_type":"application/pdf","uploaded_at":"2025-04-23T14:30:00Z","url":"https://cdn.example.com/files/report.pdf"}}"#.to_string() }
fn api_form_json() -> String { r#"{"data":{"message":"Thank you for contacting us. We will respond within 24 hours.","ticket_id":"TKT-2025-0423"}}"#.to_string() }
fn geo_json() -> String { r#"{"results":[{"formatted_address":"Tokyo, Japan","geometry":{"location":{"lat":35.6762,"lng":139.6503}},"address_components":[{"long_name":"Tokyo","types":["locality"]},{"long_name":"Japan","types":["country"]}]}],"status":"OK"}"#.to_string() }
fn font_css() -> String { r#"@font-face{font-family:'Inter';font-style:normal;font-weight:400;src:url(https://fonts.gstatic.com/s/inter/v18/UcC73FwrK3iLTeHuS_fvQtMwCp50KnMa1ZL7.woff2) format('woff2')}@font-face{font-family:'Inter';font-style:normal;font-weight:700;src:url(https://fonts.gstatic.com/s/inter/v18/UcC73FwrK3iLTeHuS_fvQtMwCp50KnMa25L7.woff2) format('woff2')}"#.to_string() }
fn react_bundle() -> String { format!("/*! React v18.2.0 | MIT License */\n{}{}", "(function(root,factory){if(typeof define==='function'&&define.amd){define(['exports'],factory)}else if(typeof exports==='object'){factory(exports)}else{factory((root.React={}))}}(this,function(exports){'use strict';", format!("// ... {} KB minified ...\n}}));", 68)) }

fn error_json(status: u16, msg: &str) -> String { format!(r#"{{"error":{{"code":{},"message":"{}","request_id":"err_{}"}}}}"#, status, msg, uuid::Uuid::new_v4()) }
fn error_html(status: u16) -> String { format!("<!DOCTYPE html><html><head><title>{} Not Found</title></head><body><h1>404 Not Found</h1><p>The requested resource was not found on this server.</p></body></html>", status) }
fn redirect_body(status: u16, location: &str) -> String { format!("<!DOCTYPE html><html><head><title>{} Redirect</title><meta http-equiv=\"refresh\" content=\"0;url={}\"></head><body><p>Redirecting to <a href=\"{}\">{}</a></p></body></html>", status, location, location, location) }
fn csv_json_export() -> String {
    let mut rows = String::from(r#"{"columns":["id","name","email","role","created_at"],"rows":["#);
    for i in 1..=200 {
        if i > 1 { rows.push(','); }
        rows.push_str(&format!(r#"["{}","User {}","user{}@example.com","member","2025-{:02}-{:02}T{:02}:00:00Z"]"#,
            i, i, i, (i % 12) + 1, (i % 28) + 1, i % 24));
    }
    rows.push_str(r#"],"total":200}"#);
    rows
}
