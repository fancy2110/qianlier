//! Declarative traffic scenario corpus.
//!
//! This module is the single source of truth for deterministic traffic used by
//! offline verification. A scenario describes *intent* (method, target, body
//! shape, expected inspection outcome) without depending on a live client, a
//! real upstream, or a specific transport. Consumers derive what they need:
//!
//! - `tooling/trafficgen` replays scenarios through a real in-process proxy and
//!   asserts the resulting [`TrafficRecord`]s.
//! - [`crate::mock`] projects scenarios into records for UI/dev seeding.
//! - The frontend consumes the exported JSON so browser-mode mock data and
//!   backend fixtures cannot drift apart.
//!
//! Adding a delivery format, status class, or inspection mode means adding a
//! scenario here once; every consumer picks it up automatically.

use serde::{Deserialize, Serialize};

use crate::record::{InspectionMode, TunnelType};

/// Body payload shape a scenario expects to travel through the proxy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FixtureBody {
    /// No body at all.
    Empty,
    /// UTF-8 text body served verbatim.
    Text { content_type: String, text: String },
    /// Binary body described by a repeating byte pattern so the corpus stays
    /// readable while still exercising non-UTF-8 paths.
    Binary {
        content_type: String,
        /// Byte pattern repeated until `size` bytes are produced.
        pattern: Vec<u8>,
        size: usize,
    },
}

impl FixtureBody {
    /// Content type advertised by the origin, if any.
    pub fn content_type(&self) -> Option<&str> {
        match self {
            FixtureBody::Empty => None,
            FixtureBody::Text { content_type, .. } => Some(content_type),
            FixtureBody::Binary { content_type, .. } => Some(content_type),
        }
    }

    /// Materialize the exact bytes the origin should send.
    pub fn bytes(&self) -> Vec<u8> {
        match self {
            FixtureBody::Empty => Vec::new(),
            FixtureBody::Text { text, .. } => text.as_bytes().to_vec(),
            FixtureBody::Binary { pattern, size, .. } => {
                if pattern.is_empty() {
                    return Vec::new();
                }
                pattern.iter().copied().cycle().take(*size).collect()
            }
        }
    }

    /// Byte length of the materialized body.
    pub fn len(&self) -> usize {
        match self {
            FixtureBody::Empty => 0,
            FixtureBody::Text { text, .. } => text.len(),
            FixtureBody::Binary { pattern, size, .. } => {
                if pattern.is_empty() {
                    0
                } else {
                    *size
                }
            }
        }
    }

    /// True when the scenario carries no payload.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Where a scenario's traffic entered the product.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FixtureIngress {
    /// Explicit HTTP proxy request (absolute-form URI).
    HttpProxy,
    /// `CONNECT` tunnel that the proxy relays without decrypting.
    ConnectPassthrough,
    /// Traffic arriving from a paired mobile device through the tunnel gateway.
    Tunnel {
        device_id: &'static str,
        device_name: &'static str,
        tunnel_type: TunnelType,
        inspection_mode: InspectionMode,
    },
}

/// One deterministic, replayable traffic scenario.
#[derive(Debug, Clone, Serialize)]
pub struct TrafficScenario {
    /// Stable identifier used in assertions and failure messages.
    pub key: &'static str,
    /// Short description of what this scenario protects against regressing.
    pub intent: &'static str,
    /// How the traffic reaches the proxy.
    pub ingress: FixtureIngress,
    pub method: &'static str,
    /// Host the client asks for. Offline runs rewrite this to a local origin.
    pub host: &'static str,
    /// Request path including any query string.
    pub path: &'static str,
    pub status: u16,
    /// Response payload the origin returns.
    pub body: FixtureBody,
    /// Extra response headers the origin must emit.
    pub response_headers: &'static [(&'static str, &'static str)],
    /// Tags copied onto the produced record's metadata.
    pub tags: &'static [&'static str],
    /// Whether the client used TLS end-to-end.
    pub tls: bool,
    /// Synthetic duration used when projecting scenarios into seed records.
    pub duration_ms: u64,
}

impl TrafficScenario {
    /// Absolute request URI as a client would send it.
    pub fn uri(&self) -> String {
        let scheme = if self.tls { "https" } else { "http" };
        format!("{scheme}://{}{}", self.host, self.path)
    }

    /// True when this scenario is expected to produce a decrypted body record.
    pub fn expects_body_capture(&self) -> bool {
        !self.body.is_empty()
            && !matches!(
                self.ingress,
                FixtureIngress::ConnectPassthrough
                    | FixtureIngress::Tunnel {
                        inspection_mode: InspectionMode::TlsPassthrough
                            | InspectionMode::RawTcp
                            | InspectionMode::UdpUnsupported,
                        ..
                    }
            )
    }
}

const JSON_BODY: &str = r#"{"users":[{"id":1,"name":"Ada","roles":["admin"]},{"id":2,"name":"Linus","roles":["dev"]}],"page":{"total":2,"next":null}}"#;
const GRAPHQL_BODY: &str =
    r#"{"data":{"viewer":{"login":"qianlier","repositories":{"totalCount":3}}}}"#;
const XML_BODY: &str = r#"<?xml version="1.0" encoding="UTF-8"?><catalog><item id="1"><title>Qianlier</title></item></catalog>"#;
const HTML_BODY: &str =
    "<!doctype html><html><head><title>Qianlier</title></head><body><h1>ok</h1></body></html>";
const CSS_BODY: &str = ":root{--accent:#4f8cff}body{margin:0;font-family:system-ui}";
const TEXT_BODY: &str = "User-agent: *\nDisallow: /private\nAllow: /\n";
const ERROR_BODY: &str = r#"{"error":{"code":"rate_limited","message":"too many requests"}}"#;

/// PNG magic bytes plus filler so image sniffing has a realistic prefix.
const PNG_PREFIX: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

/// The full scenario corpus.
///
/// Every entry must stay deterministic: no clocks, no randomness, no network
/// dependency. Ordering is stable so snapshot-style assertions remain readable.
pub fn traffic_scenarios() -> Vec<TrafficScenario> {
    vec![
        TrafficScenario {
            key: "http-json-200",
            intent: "plain HTTP JSON response is captured with a decoded text body",
            ingress: FixtureIngress::HttpProxy,
            method: "GET",
            host: "api.example.com",
            path: "/v1/users?page=1",
            status: 200,
            body: FixtureBody::Text {
                content_type: "application/json".to_string(),
                text: JSON_BODY.to_string(),
            },
            response_headers: &[("cache-control", "no-store")],
            tags: &["fixture", "format-json"],
            tls: false,
            duration_ms: 54,
        },
        TrafficScenario {
            key: "http-graphql-200",
            intent: "GraphQL POST keeps its operation payload for the GraphQL inspector",
            ingress: FixtureIngress::HttpProxy,
            method: "POST",
            host: "api.example.com",
            path: "/graphql",
            status: 200,
            body: FixtureBody::Text {
                content_type: "application/json".to_string(),
                text: GRAPHQL_BODY.to_string(),
            },
            response_headers: &[],
            tags: &["fixture", "format-json", "graphql"],
            tls: false,
            duration_ms: 88,
        },
        TrafficScenario {
            key: "http-xml-200",
            intent: "XML responses keep their MIME type and text body",
            ingress: FixtureIngress::HttpProxy,
            method: "GET",
            host: "cdn.example.com",
            path: "/feed.xml",
            status: 200,
            body: FixtureBody::Text {
                content_type: "application/xml".to_string(),
                text: XML_BODY.to_string(),
            },
            response_headers: &[],
            tags: &["fixture", "format-xml"],
            tls: false,
            duration_ms: 61,
        },
        TrafficScenario {
            key: "http-html-200",
            intent: "HTML documents render in the body viewer",
            ingress: FixtureIngress::HttpProxy,
            method: "GET",
            host: "example.com",
            path: "/",
            status: 200,
            body: FixtureBody::Text {
                content_type: "text/html; charset=utf-8".to_string(),
                text: HTML_BODY.to_string(),
            },
            response_headers: &[],
            tags: &["fixture", "format-html"],
            tls: false,
            duration_ms: 45,
        },
        TrafficScenario {
            key: "http-css-200",
            intent: "CSS bodies stay pretty-printable text, not binary",
            ingress: FixtureIngress::HttpProxy,
            method: "GET",
            host: "cdn.example.com",
            path: "/assets/app.css",
            status: 200,
            body: FixtureBody::Text {
                content_type: "text/css".to_string(),
                text: CSS_BODY.to_string(),
            },
            response_headers: &[],
            tags: &["fixture", "format-css"],
            tls: false,
            duration_ms: 22,
        },
        TrafficScenario {
            key: "http-text-200",
            intent: "plain text bodies are captured verbatim",
            ingress: FixtureIngress::HttpProxy,
            method: "GET",
            host: "example.com",
            path: "/robots.txt",
            status: 200,
            body: FixtureBody::Text {
                content_type: "text/plain".to_string(),
                text: TEXT_BODY.to_string(),
            },
            response_headers: &[],
            tags: &["fixture", "format-text"],
            tls: false,
            duration_ms: 18,
        },
        TrafficScenario {
            key: "http-png-200",
            intent: "binary image bodies survive capture without UTF-8 corruption",
            ingress: FixtureIngress::HttpProxy,
            method: "GET",
            host: "cdn.example.com",
            path: "/logo.png",
            status: 200,
            body: FixtureBody::Binary {
                content_type: "image/png".to_string(),
                pattern: PNG_PREFIX.to_vec(),
                size: 512,
            },
            response_headers: &[],
            tags: &["fixture", "format-image"],
            tls: false,
            duration_ms: 72,
        },
        TrafficScenario {
            key: "http-octet-200",
            intent: "octet-stream downloads are recorded as binary",
            ingress: FixtureIngress::HttpProxy,
            method: "GET",
            host: "cdn.example.com",
            path: "/download/blob.bin",
            status: 200,
            body: FixtureBody::Binary {
                content_type: "application/octet-stream".to_string(),
                pattern: vec![0x00, 0x01, 0x02, 0xFD, 0xFE, 0xFF],
                size: 1024,
            },
            response_headers: &[("content-disposition", "attachment; filename=blob.bin")],
            tags: &["fixture", "format-binary"],
            tls: false,
            duration_ms: 130,
        },
        TrafficScenario {
            key: "http-empty-204",
            intent: "bodyless responses do not fabricate an empty body record",
            ingress: FixtureIngress::HttpProxy,
            method: "DELETE",
            host: "api.example.com",
            path: "/v1/users/2",
            status: 204,
            body: FixtureBody::Empty,
            response_headers: &[],
            tags: &["fixture", "status-2xx"],
            tls: false,
            duration_ms: 31,
        },
        TrafficScenario {
            key: "http-redirect-302",
            intent: "redirects are recorded without following them upstream",
            ingress: FixtureIngress::HttpProxy,
            method: "GET",
            host: "example.com",
            path: "/old-path",
            status: 302,
            body: FixtureBody::Empty,
            response_headers: &[("location", "http://example.com/new-path")],
            tags: &["fixture", "status-3xx"],
            tls: false,
            duration_ms: 27,
        },
        TrafficScenario {
            key: "http-notmodified-304",
            intent: "conditional requests keep 304 semantics for the cache inspector",
            ingress: FixtureIngress::HttpProxy,
            method: "GET",
            host: "cdn.example.com",
            path: "/assets/app.js",
            status: 304,
            body: FixtureBody::Empty,
            response_headers: &[("etag", "\"v3\"")],
            tags: &["fixture", "status-3xx", "cache-hit"],
            tls: false,
            duration_ms: 12,
        },
        TrafficScenario {
            key: "http-unauthorized-401",
            intent: "auth failures surface the error body for debugging",
            ingress: FixtureIngress::HttpProxy,
            method: "GET",
            host: "api.example.com",
            path: "/v1/me",
            status: 401,
            body: FixtureBody::Text {
                content_type: "application/json".to_string(),
                text: r#"{"error":"unauthorized"}"#.to_string(),
            },
            response_headers: &[("www-authenticate", "Bearer")],
            tags: &["fixture", "status-4xx"],
            tls: false,
            duration_ms: 40,
        },
        TrafficScenario {
            key: "http-ratelimited-429",
            intent: "rate limiting keeps retry metadata visible",
            ingress: FixtureIngress::HttpProxy,
            method: "POST",
            host: "api.example.com",
            path: "/v1/search",
            status: 429,
            body: FixtureBody::Text {
                content_type: "application/json".to_string(),
                text: ERROR_BODY.to_string(),
            },
            response_headers: &[("retry-after", "30")],
            tags: &["fixture", "status-4xx"],
            tls: false,
            duration_ms: 35,
        },
        TrafficScenario {
            key: "http-servererror-500",
            intent: "upstream failures are recorded as 5xx rather than dropped",
            ingress: FixtureIngress::HttpProxy,
            method: "GET",
            host: "api.example.com",
            path: "/v1/reports",
            status: 500,
            body: FixtureBody::Text {
                content_type: "text/plain".to_string(),
                text: "internal server error".to_string(),
            },
            response_headers: &[],
            tags: &["fixture", "status-5xx"],
            tls: false,
            duration_ms: 210,
        },
        TrafficScenario {
            key: "connect-passthrough",
            intent: "CONNECT relays bytes untouched and records metadata only",
            ingress: FixtureIngress::ConnectPassthrough,
            method: "CONNECT",
            host: "secure.example.com",
            path: "/",
            status: 200,
            body: FixtureBody::Text {
                content_type: "application/octet-stream".to_string(),
                text: "ping-through-connect".to_string(),
            },
            response_headers: &[],
            tags: &["fixture", "connect", "passthrough"],
            tls: true,
            duration_ms: 65,
        },
        TrafficScenario {
            key: "tunnel-http-200",
            intent: "tunnel HTTP traffic keeps device attribution and full capture",
            ingress: FixtureIngress::Tunnel {
                device_id: "device-pixel-8",
                device_name: "Pixel 8",
                tunnel_type: TunnelType::LanDirect,
                inspection_mode: InspectionMode::Http,
            },
            method: "GET",
            host: "mobile-api.example.com",
            path: "/v1/feed",
            status: 200,
            body: FixtureBody::Text {
                content_type: "application/json".to_string(),
                text: r#"{"items":[{"id":"a"},{"id":"b"}]}"#.to_string(),
            },
            response_headers: &[],
            tags: &["fixture", "tunnel", "format-json"],
            tls: false,
            duration_ms: 96,
        },
        TrafficScenario {
            key: "tunnel-tls-passthrough",
            intent: "pinned TLS from a device degrades to passthrough metadata, not a fake body",
            ingress: FixtureIngress::Tunnel {
                device_id: "device-pixel-8",
                device_name: "Pixel 8",
                tunnel_type: TunnelType::LanDirect,
                inspection_mode: InspectionMode::TlsPassthrough,
            },
            method: "CONNECT",
            host: "pinned.example.com",
            path: "/",
            status: 200,
            body: FixtureBody::Empty,
            response_headers: &[],
            tags: &["fixture", "tunnel", "passthrough"],
            tls: true,
            duration_ms: 58,
        },
    ]
}

/// Look up a scenario by its stable key.
pub fn scenario(key: &str) -> Option<TrafficScenario> {
    traffic_scenarios()
        .into_iter()
        .find(|scenario| scenario.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn scenario_keys_are_unique() {
        let scenarios = traffic_scenarios();
        let keys: HashSet<&str> = scenarios.iter().map(|scenario| scenario.key).collect();
        assert_eq!(
            keys.len(),
            scenarios.len(),
            "scenario keys must be unique to stay addressable in assertions"
        );
    }

    #[test]
    fn corpus_covers_every_delivery_format() {
        let scenarios = traffic_scenarios();
        for tag in [
            "format-json",
            "format-xml",
            "format-html",
            "format-css",
            "format-text",
            "format-image",
            "format-binary",
        ] {
            assert!(
                scenarios
                    .iter()
                    .any(|scenario| scenario.tags.contains(&tag)),
                "corpus must keep a scenario tagged {tag}"
            );
        }
    }

    #[test]
    fn corpus_covers_every_status_class() {
        let scenarios = traffic_scenarios();
        for (label, range) in [
            ("2xx", 200..300),
            ("3xx", 300..400),
            ("4xx", 400..500),
            ("5xx", 500..600),
        ] {
            assert!(
                scenarios
                    .iter()
                    .any(|scenario| range.contains(&scenario.status)),
                "corpus must keep a {label} scenario"
            );
        }
    }

    #[test]
    fn corpus_covers_every_ingress() {
        let scenarios = traffic_scenarios();
        assert!(
            scenarios
                .iter()
                .any(|s| matches!(s.ingress, FixtureIngress::HttpProxy))
        );
        assert!(
            scenarios
                .iter()
                .any(|s| matches!(s.ingress, FixtureIngress::ConnectPassthrough))
        );
        assert!(
            scenarios
                .iter()
                .any(|s| matches!(s.ingress, FixtureIngress::Tunnel { .. }))
        );
    }

    #[test]
    fn binary_bodies_materialize_to_the_declared_size() {
        let body = FixtureBody::Binary {
            content_type: "application/octet-stream".to_string(),
            pattern: vec![1, 2, 3],
            size: 8,
        };
        assert_eq!(body.bytes(), vec![1, 2, 3, 1, 2, 3, 1, 2]);
        assert_eq!(body.len(), 8);
    }

    #[test]
    fn png_fixture_keeps_image_magic_bytes() {
        let scenario = scenario("http-png-200").expect("png scenario");
        let bytes = scenario.body.bytes();
        assert_eq!(&bytes[..8], &PNG_PREFIX);
    }

    #[test]
    fn passthrough_scenarios_do_not_expect_body_capture() {
        let connect = scenario("connect-passthrough").expect("connect scenario");
        assert!(!connect.expects_body_capture());
        let tunnel = scenario("tunnel-tls-passthrough").expect("tunnel scenario");
        assert!(!tunnel.expects_body_capture());
        let http = scenario("http-json-200").expect("json scenario");
        assert!(http.expects_body_capture());
    }
}
