//! Dev/UI seed records projected from the fixture scenario corpus.
//!
//! This module holds no traffic data of its own. Every record is derived from
//! [`crate::fixtures::traffic_scenarios`], so UI seeding, offline replay
//! assertions, and the frontend's browser-mode mock all describe the same
//! scenarios. Add scenarios in `fixtures.rs`, never here.

use std::collections::HashMap;
use std::net::SocketAddr;

use crate::fixtures::{FixtureBody, FixtureIngress, TrafficScenario, traffic_scenarios};
use crate::record::{BodyRecord, RequestRecord, ResponseRecord, TrafficRecord};

/// Deterministic client address used for projected records.
const CLIENT_ADDR: ([u8; 4], u16) = ([192, 168, 1, 100], 54321);
/// Deterministic local proxy address used for projected records.
const SERVER_ADDR: ([u8; 4], u16) = ([127, 0, 0, 1], 8080);

/// Project the whole fixture corpus into `TrafficRecord`s for UI seeding.
pub fn create_mock_traffic_records() -> Vec<TrafficRecord> {
    traffic_scenarios()
        .iter()
        .enumerate()
        .map(|(index, scenario)| scenario_to_record(scenario, index))
        .collect()
}

/// Project a single scenario into a `TrafficRecord`.
///
/// `index` only feeds the synthetic timing offsets so seeded records render a
/// readable waterfall; it never affects captured content.
pub fn scenario_to_record(scenario: &TrafficScenario, index: usize) -> TrafficRecord {
    let client: SocketAddr = CLIENT_ADDR.into();
    let server: SocketAddr = SERVER_ADDR.into();

    let request = RequestRecord {
        method: scenario.method.to_string(),
        uri: scenario.uri(),
        scheme: Some(if scenario.tls { "https" } else { "http" }.to_string()),
        host: Some(scenario.host.to_string()),
        path: scenario.path.to_string(),
        query: scenario
            .path
            .split_once('?')
            .map(|(_, query)| query.to_string()),
        headers: headers_from_pairs(&[
            ("host", scenario.host),
            ("user-agent", "Qianlier-Fixture/1.0"),
            ("accept", "*/*"),
        ]),
        body: None,
        content_type: None,
        content_length: None,
    };

    let mut record = match scenario.ingress {
        FixtureIngress::Tunnel {
            device_id,
            device_name,
            tunnel_type,
            inspection_mode,
        } => {
            let mut record = TrafficRecord::new(request, client, server);
            record.metadata.source = crate::record::TrafficSource::Tunnel;
            record.metadata.device_id = Some(device_id.to_string());
            record.metadata.device_name = Some(device_name.to_string());
            record.metadata.connection_id = Some(format!("conn-{}", scenario.key));
            record.metadata.tunnel_type = Some(tunnel_type);
            record.metadata.inspection_mode = Some(inspection_mode);
            record
        }
        FixtureIngress::HttpProxy | FixtureIngress::ConnectPassthrough => {
            TrafficRecord::new(request, client, server)
        }
    };

    record.metadata.tls_enabled = scenario.tls;
    if scenario.tls {
        record.metadata.tls_version = Some("TLS 1.3".to_string());
        record.metadata.cipher_suite = Some("TLS13_AES_128_GCM_SHA256".to_string());
    }
    record.metadata.http_version = if scenario.tls { "HTTP/2.0" } else { "HTTP/1.1" }.to_string();
    record.metadata.tags = scenario.tags.iter().map(|tag| tag.to_string()).collect();

    let mut response_headers = headers_from_pairs(&[("server", "qianlier-fixture")]);
    if let Some(content_type) = scenario.body.content_type() {
        response_headers
            .entry("content-type".to_string())
            .or_default()
            .push(content_type.to_string());
    }
    for (name, value) in scenario.response_headers {
        response_headers
            .entry(name.to_string())
            .or_default()
            .push(value.to_string());
    }

    let body = if scenario.expects_body_capture() {
        Some(body_record(&scenario.body))
    } else {
        None
    };
    let content_length = if scenario.body.is_empty() {
        None
    } else {
        Some(scenario.body.len() as u64)
    };

    record.set_response(ResponseRecord {
        status_code: scenario.status,
        status_text: status_text(scenario.status).to_string(),
        headers: response_headers,
        body,
        content_type: scenario.body.content_type().map(String::from),
        content_length,
        body_omitted: false,
    });

    apply_timing(&mut record, scenario, index);
    record
}

fn body_record(body: &FixtureBody) -> BodyRecord {
    match body {
        FixtureBody::Empty => BodyRecord::empty(),
        FixtureBody::Text { text, .. } => BodyRecord::new_text(text.clone(), false),
        FixtureBody::Binary { .. } => BodyRecord::new_base64(&body.bytes(), false),
    }
}

/// Spread synthetic phase timestamps across the scenario duration so the timing
/// tab has a plausible waterfall to render.
fn apply_timing(record: &mut TrafficRecord, scenario: &TrafficScenario, index: usize) {
    let duration = scenario.duration_ms;
    let start = record.timing.start_time + index as u64 * 25;
    record.timing.start_time = start;
    record.timing.total_duration_ms = Some(duration);
    record.timing.end_time = Some(start + duration);
    record.timing.dns_end = Some(start + duration / 8);
    record.timing.connect_end = Some(start + duration / 4);
    if scenario.tls {
        record.timing.tls_end = Some(start + duration / 2);
    }
    record.timing.request_time = Some(start + duration / 2);
    record.timing.ttfb = Some(duration.saturating_mul(3) / 4);
    record.timing.response_time = Some(start + duration.saturating_mul(3) / 4);
}

fn status_text(code: u16) -> &'static str {
    http::StatusCode::from_u16(code)
        .ok()
        .and_then(|status| status.canonical_reason())
        .unwrap_or("Unknown")
}

fn headers_from_pairs(pairs: &[(&str, &str)]) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for (name, value) in pairs {
        map.entry(name.to_string())
            .or_default()
            .push(value.to_string());
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::scenario;
    use crate::record::{BodyContent, InspectionMode, TrafficSource};

    #[test]
    fn every_scenario_projects_to_a_record() {
        let scenarios = traffic_scenarios();
        let records = create_mock_traffic_records();
        assert_eq!(records.len(), scenarios.len());
        for (scenario, record) in scenarios.iter().zip(records.iter()) {
            assert_eq!(record.request.method, scenario.method);
            assert_eq!(record.request.uri, scenario.uri());
            assert_eq!(
                record
                    .response
                    .as_ref()
                    .map(|response| response.status_code),
                Some(scenario.status)
            );
        }
    }

    #[test]
    fn text_scenarios_project_decoded_text_bodies() {
        let target = scenario("http-json-200").expect("json scenario");
        let record = scenario_to_record(&target, 0);
        let body = record
            .response
            .as_ref()
            .and_then(|response| response.body.as_ref())
            .expect("json body");
        match &body.content {
            BodyContent::Text(text) => assert!(text.contains("\"users\"")),
            other => panic!("expected decoded text body, got {other:?}"),
        }
    }

    #[test]
    fn binary_scenarios_project_base64_bodies_with_original_size() {
        let target = scenario("http-png-200").expect("png scenario");
        let record = scenario_to_record(&target, 0);
        let response = record.response.as_ref().expect("response");
        assert_eq!(response.content_length, Some(512));
        let body = response.body.as_ref().expect("binary body");
        assert!(matches!(body.content, BodyContent::Base64(_)));
    }

    #[test]
    fn bodyless_scenarios_do_not_project_a_body_record() {
        for key in [
            "http-empty-204",
            "http-redirect-302",
            "http-notmodified-304",
        ] {
            let target = scenario(key).expect("scenario");
            let record = scenario_to_record(&target, 0);
            let response = record.response.as_ref().expect("response");
            assert!(response.body.is_none(), "{key} must not fabricate a body");
            assert!(response.content_length.is_none());
        }
    }

    #[test]
    fn tunnel_scenarios_project_device_attribution() {
        let target = scenario("tunnel-http-200").expect("tunnel scenario");
        let record = scenario_to_record(&target, 0);
        assert!(matches!(record.metadata.source, TrafficSource::Tunnel));
        assert_eq!(record.metadata.device_name.as_deref(), Some("Pixel 8"));
        assert_eq!(
            record.metadata.inspection_mode,
            Some(InspectionMode::Http),
            "tunnel HTTP must claim full inspection"
        );
    }

    #[test]
    fn passthrough_scenarios_project_metadata_without_a_body() {
        let target = scenario("tunnel-tls-passthrough").expect("passthrough scenario");
        let record = scenario_to_record(&target, 0);
        assert_eq!(
            record.metadata.inspection_mode,
            Some(InspectionMode::TlsPassthrough)
        );
        assert!(
            record.response.as_ref().expect("response").body.is_none(),
            "passthrough must not claim decrypted content"
        );
    }

    #[test]
    fn projected_timing_is_internally_consistent() {
        for (index, target) in traffic_scenarios().iter().enumerate() {
            let record = scenario_to_record(target, index);
            let start = record.timing.start_time;
            let end = record.timing.end_time.expect("end time");
            assert!(end >= start, "{} has inverted timing", target.key);
            for value in [
                record.timing.dns_end,
                record.timing.connect_end,
                record.timing.request_time,
                record.timing.response_time,
            ]
            .into_iter()
            .flatten()
            {
                assert!(
                    value >= start && value <= end,
                    "{} phase timestamp escapes the request window",
                    target.key
                );
            }
        }
    }
}
