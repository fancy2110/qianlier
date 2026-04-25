use std::collections::HashMap;
use std::net::SocketAddr;

use crate::record::{BodyRecord, RequestRecord, ResponseRecord, TrafficRecord};

pub fn create_mock_traffic_records() -> Vec<TrafficRecord> {
    let client: SocketAddr = "192.168.1.100:54321".parse().unwrap();
    let server: SocketAddr = "127.0.0.1:8080".parse().unwrap();

    vec![
        create_h3_record(client, server),
        create_http2_record(client, server),
        create_https_cached_record(client, server),
        create_load_balanced_record(client, server),
        create_blocked_record(client, server),
        create_large_response_record(client, server),
        create_websocket_upgrade_record(client, server),
        create_api_post_record(client, server),
    ]
}

fn create_h3_record(client: SocketAddr, server: SocketAddr) -> TrafficRecord {
    let mut record = TrafficRecord::new(
        RequestRecord {
            method: "GET".to_string(),
            uri: "https://example.com/".to_string(),
            scheme: Some("https".to_string()),
            host: Some("example.com".to_string()),
            path: "/".to_string(),
            query: None,
            headers: headers_from_pairs(&[
                ("Host", "example.com"),
                ("User-Agent", "Chrome/120"),
                ("Accept", "text/html"),
            ]),
            body: None,
            content_type: None,
            content_length: None,
        },
        client,
        server,
    );

    record.metadata.http_version = "HTTP/3.0".to_string();
    record.metadata.tls_enabled = true;
    record.metadata.tls_version = Some("TLS 1.3".to_string());
    record.metadata.tags.push("h3".to_string());
    record.metadata.tags.push("quic".to_string());

    record.set_response(ResponseRecord {
        status_code: 200,
        status_text: "OK".to_string(),
        headers: headers_from_pairs(&[
            ("Content-Type", "text/html; charset=utf-8"),
            ("Content-Length", "1256"),
            ("Server", "qianlier-proxy"),
            ("Alt-Svc", r#"h3=":443""#),
        ]),
        body: Some(BodyRecord::new_text(
            "<html><body><h1>Hello via HTTP/3!</h1></body></html>".to_string(),
            false,
        )),
        content_type: Some("text/html; charset=utf-8".to_string()),
        content_length: Some(1256),
    });

    record.timing.total_duration_ms = Some(45);
    record
}

fn create_http2_record(client: SocketAddr, server: SocketAddr) -> TrafficRecord {
    let mut record = TrafficRecord::new(
        RequestRecord {
            method: "GET".to_string(),
            uri: "https://api.example.com/users".to_string(),
            scheme: Some("https".to_string()),
            host: Some("api.example.com".to_string()),
            path: "/users".to_string(),
            query: Some("page=1&limit=20".to_string()),
            headers: headers_from_pairs(&[
                ("Host", "api.example.com"),
                ("Authorization", "Bearer ***REDACTED***"),
                ("Accept", "application/json"),
            ]),
            body: None,
            content_type: None,
            content_length: None,
        },
        client,
        server,
    );

    record.metadata.http_version = "HTTP/2.0".to_string();
    record.metadata.tls_enabled = true;

    record.set_response(ResponseRecord {
        status_code: 200,
        status_text: "OK".to_string(),
        headers: headers_from_pairs(&[
            ("Content-Type", "application/json"),
            ("Content-Length", "320"),
        ]),
        body: Some(BodyRecord::new_text(
            r#"{"users":[{"id":1,"name":"Alice"},{"id":2,"name":"Bob"}],"total":2}"#.to_string(),
            false,
        )),
        content_type: Some("application/json".to_string()),
        content_length: Some(320),
    });

    record.timing.total_duration_ms = Some(120);
    record
}

fn create_https_cached_record(client: SocketAddr, server: SocketAddr) -> TrafficRecord {
    let mut record = TrafficRecord::new(
        RequestRecord {
            method: "GET".to_string(),
            uri: "https://cdn.example.com/static/logo.png".to_string(),
            scheme: Some("https".to_string()),
            host: Some("cdn.example.com".to_string()),
            path: "/static/logo.png".to_string(),
            query: None,
            headers: headers_from_pairs(&[("Host", "cdn.example.com"), ("Accept", "image/*")]),
            body: None,
            content_type: None,
            content_length: None,
        },
        client,
        server,
    );

    record.metadata.http_version = "HTTP/2.0".to_string();
    record.metadata.tls_enabled = true;
    record.metadata.tags.push("cache-hit".to_string());

    record.set_response(ResponseRecord {
        status_code: 304,
        status_text: "Not Modified".to_string(),
        headers: headers_from_pairs(&[
            ("Content-Type", "image/png"),
            ("X-Cache", "HIT"),
            ("Cache-Control", "public, max-age=3600"),
        ]),
        body: Some(BodyRecord::empty()),
        content_type: Some("image/png".to_string()),
        content_length: Some(0),
    });

    record.timing.total_duration_ms = Some(5);
    record
}

fn create_load_balanced_record(client: SocketAddr, server: SocketAddr) -> TrafficRecord {
    let mut record = TrafficRecord::new(
        RequestRecord {
            method: "POST".to_string(),
            uri: "http://backend.local:3000/api/task".to_string(),
            scheme: Some("http".to_string()),
            host: Some("backend.local".to_string()),
            path: "/api/task".to_string(),
            query: None,
            headers: headers_from_pairs(&[
                ("Host", "backend.local"),
                ("Content-Type", "application/json"),
            ]),
            body: Some(BodyRecord::new_text(
                r#"{"task":"process_data","priority":"high"}"#.to_string(),
                false,
            )),
            content_type: Some("application/json".to_string()),
            content_length: Some(42),
        },
        client,
        server,
    );

    record.metadata.http_version = "HTTP/1.1".to_string();
    record.metadata.tags.push("lb-upstream-2".to_string());
    record.metadata.tags.push("round-robin".to_string());

    record.set_response(ResponseRecord {
        status_code: 201,
        status_text: "Created".to_string(),
        headers: headers_from_pairs(&[
            ("Content-Type", "application/json"),
            ("X-Upstream", "backend-2"),
        ]),
        body: Some(BodyRecord::new_text(
            r#"{"task_id":"abc-123","status":"queued"}"#.to_string(),
            false,
        )),
        content_type: Some("application/json".to_string()),
        content_length: Some(45),
    });

    record.timing.total_duration_ms = Some(230);
    record
}

fn create_blocked_record(client: SocketAddr, server: SocketAddr) -> TrafficRecord {
    let mut record = TrafficRecord::new(
        RequestRecord {
            method: "GET".to_string(),
            uri: "https://blocked.ads.com/tracker.js".to_string(),
            scheme: Some("https".to_string()),
            host: Some("blocked.ads.com".to_string()),
            path: "/tracker.js".to_string(),
            query: None,
            headers: headers_from_pairs(&[
                ("Host", "blocked.ads.com"),
                ("User-Agent", "Mozilla/5.0"),
            ]),
            body: None,
            content_type: None,
            content_length: None,
        },
        client,
        server,
    );

    record.metadata.http_version = "HTTP/1.1".to_string();
    record.metadata.tags.push("blocked".to_string());
    record.metadata.tags.push("filter-matched".to_string());

    record.set_response(ResponseRecord {
        status_code: 403,
        status_text: "Forbidden".to_string(),
        headers: headers_from_pairs(&[
            ("Content-Type", "application/json"),
            ("Server", "qianlier-proxy"),
        ]),
        body: Some(BodyRecord::new_text(
            r#"{"error":"Request blocked by proxy rules","status":403}"#.to_string(),
            false,
        )),
        content_type: Some("application/json".to_string()),
        content_length: Some(51),
    });

    record.timing.total_duration_ms = Some(1);
    record
}

fn create_large_response_record(client: SocketAddr, server: SocketAddr) -> TrafficRecord {
    let mut record = TrafficRecord::new(
        RequestRecord {
            method: "GET".to_string(),
            uri: "https://data.example.com/export.csv".to_string(),
            scheme: Some("https".to_string()),
            host: Some("data.example.com".to_string()),
            path: "/export.csv".to_string(),
            query: None,
            headers: headers_from_pairs(&[("Host", "data.example.com"), ("Accept", "text/csv")]),
            body: None,
            content_type: None,
            content_length: None,
        },
        client,
        server,
    );

    record.metadata.http_version = "HTTP/2.0".to_string();
    record.metadata.tls_enabled = true;

    let csv_body = "id,name,value\n1,Alice,100\n2,Bob,200\n3,Charlie,300\n".to_string();
    record.set_response(ResponseRecord {
        status_code: 200,
        status_text: "OK".to_string(),
        headers: headers_from_pairs(&[
            ("Content-Type", "text/csv"),
            ("Content-Disposition", "attachment; filename=export.csv"),
        ]),
        body: Some(BodyRecord::new_text(csv_body, false)),
        content_type: Some("text/csv".to_string()),
        content_length: Some(200),
    });

    record.timing.total_duration_ms = Some(350);
    record
}

fn create_websocket_upgrade_record(client: SocketAddr, server: SocketAddr) -> TrafficRecord {
    let mut record = TrafficRecord::new(
        RequestRecord {
            method: "GET".to_string(),
            uri: "wss://ws.example.com/chat".to_string(),
            scheme: Some("wss".to_string()),
            host: Some("ws.example.com".to_string()),
            path: "/chat".to_string(),
            query: None,
            headers: headers_from_pairs(&[
                ("Host", "ws.example.com"),
                ("Upgrade", "websocket"),
                ("Connection", "Upgrade"),
                ("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="),
                ("Sec-WebSocket-Version", "13"),
            ]),
            body: None,
            content_type: None,
            content_length: None,
        },
        client,
        server,
    );

    record.metadata.http_version = "HTTP/1.1".to_string();
    record.metadata.tls_enabled = true;
    record.metadata.tags.push("websocket".to_string());

    record.set_response(ResponseRecord {
        status_code: 101,
        status_text: "Switching Protocols".to_string(),
        headers: headers_from_pairs(&[
            ("Upgrade", "websocket"),
            ("Connection", "Upgrade"),
            ("Sec-WebSocket-Accept", "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="),
        ]),
        body: Some(BodyRecord::empty()),
        content_type: None,
        content_length: None,
    });

    record.timing.total_duration_ms = Some(80);
    record
}

fn create_api_post_record(client: SocketAddr, server: SocketAddr) -> TrafficRecord {
    let mut record = TrafficRecord::new(
        RequestRecord {
            method: "POST".to_string(),
            uri: "https://api.example.com/data".to_string(),
            scheme: Some("https".to_string()),
            host: Some("api.example.com".to_string()),
            path: "/data".to_string(),
            query: None,
            headers: headers_from_pairs(&[
                ("Host", "api.example.com"),
                ("Content-Type", "application/json"),
                ("Authorization", "Bearer ***REDACTED***"),
            ]),
            body: Some(BodyRecord::new_text(
                r#"{"name":"test","value":42}"#.to_string(),
                false,
            )),
            content_type: Some("application/json".to_string()),
            content_length: Some(25),
        },
        client,
        server,
    );

    record.metadata.http_version = "HTTP/2.0".to_string();
    record.metadata.tls_enabled = true;

    record.set_response(ResponseRecord {
        status_code: 422,
        status_text: "Unprocessable Entity".to_string(),
        headers: headers_from_pairs(&[("Content-Type", "application/json")]),
        body: Some(BodyRecord::new_text(
            r#"{"error":"Validation failed","field":"name","message":"Name already exists"}"#
                .to_string(),
            false,
        )),
        content_type: Some("application/json".to_string()),
        content_length: Some(78),
    });

    record.timing.total_duration_ms = Some(180);
    record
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
        assert_eq!(records.len(), 8);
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
}
