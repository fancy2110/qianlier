//! Shared, pure presentation state for session rows, tree buckets and
//! accessible names.
//!
//! Evidence comes from the native proxy record. Never infer a local tunnel
//! diagnosis from TLS intent, ordinary headers, HAR tags or an empty path:
//! those survive export/import and can describe an ordinary HTTP response.
use crate::model::measurement::Measurement;

/// Fixed-size trusted stage of a native CONNECT tunnel record.
///
/// Extracted once from the native record and carried by both hot and cold
/// summaries. It is intentionally `serde(skip)` so frozen serialized DTOs do
/// not change. HAR imports have no native stage and fall back to ordinary HTTP
/// classification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ConnectionStage {
    #[default]
    None,
    /// CONNECT 200 sent; the client TLS handshake has not finished yet.
    ConnectAccepted,
    /// Client TLS accepted and decrypted (does not imply an inner response).
    ConnectDecrypted,
    /// Tunnel relayed without decryption.
    ConnectPassthrough,
    /// Local client TLS handshake failed; status 525 is a local diagnostic.
    ConnectClientTlsFailed,
    /// Passthrough upstream TCP dial failed after CONNECT 200.
    ConnectDialFailed,
}

impl ConnectionStage {
    /// Classify only from native fields: method, trusted timing failure and
    /// the native inspection mode/connection identity. Response headers, tags,
    /// TLS intent and path are never used.
    pub fn from_proxy(record: &proxy::TrafficRecord) -> Self {
        if record.request.method != "CONNECT" {
            return Self::None;
        }
        let failure = record
            .timing
            .network
            .as_ref()
            .and_then(|network| network.failure);
        match failure {
            Some(proxy::timing::Failure::ClientTls) => return Self::ConnectClientTlsFailed,
            Some(proxy::timing::Failure::Dial) => return Self::ConnectDialFailed,
            // Other native failures stay ordinary HTTP outcomes.
            Some(_) => return Self::None,
            None => {}
        }
        match record.metadata.inspection_mode {
            Some(proxy::InspectionMode::HttpsMitm) => Self::ConnectDecrypted,
            Some(proxy::InspectionMode::TlsPassthrough) => Self::ConnectPassthrough,
            // Accepted records keep their own tunnel ID. HAR imports and inner
            // decrypted requests do not share the CONNECT record identity.
            None if record.metadata.connection_id.as_deref() == Some(record.id.as_str()) => {
                Self::ConnectAccepted
            }
            _ => Self::None,
        }
    }
}

/// Semantic status glyphs used by the shared state table. This is not a
/// parallel application icon enum: it covers only the states classified here
/// and maps 1:1 to `gpui_kit::assets::IconName` in the desktop layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StateGlyph {
    None,
    Clock,
    LockOpen,
    ShieldOff,
    ShieldAlert,
    Unplug,
    CircleCheck,
    CircleArrowRight,
    TriangleAlert,
    CircleX,
    CircleAlert,
    ArrowLeftRight,
    Eye,
    EyeOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatusTone {
    Neutral,
    Success,
    Info,
    Warning,
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatusKind {
    ConnectClientTlsFailed,
    ConnectDialFailed,
    ConnectAccepted,
    ConnectDecrypted,
    ConnectPassthrough,
    /// Mixed native CONNECT failures in one bucket: common stage only.
    ConnectFailed,
    Success,
    NotModified,
    Redirect,
    SwitchingProtocols,
    Informational,
    ClientError,
    ServerError,
    Interrupted,
    NoResponse,
    Pending,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StatusClass {
    pub kind: StatusKind,
    pub glyph: StateGlyph,
    pub tone: StatusTone,
    /// Exact HTTP status code from the record, including local CONNECT 525
    /// and the 200 already sent before a passthrough dial failed.
    pub code: Option<u16>,
    /// Whether a shape cue is required in addition to color and text.
    pub shape_hint: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatusEvidence {
    pub stage: ConnectionStage,
    pub status_code: Option<u16>,
    /// Trusted native transport failure (for example an interrupted download).
    pub transfer_failed: bool,
    /// Native stream is still in progress and has no final response yet.
    pub pending: bool,
}

/// Classify a proxy record from its reliable stage first, then its response.
pub fn classify_status(evidence: StatusEvidence) -> StatusClass {
    let code = evidence.status_code;
    match evidence.stage {
        ConnectionStage::ConnectClientTlsFailed => {
            return StatusClass {
                kind: StatusKind::ConnectClientTlsFailed,
                glyph: StateGlyph::ShieldAlert,
                tone: StatusTone::Danger,
                code,
                shape_hint: true,
            };
        }
        ConnectionStage::ConnectDialFailed => {
            return StatusClass {
                kind: StatusKind::ConnectDialFailed,
                glyph: StateGlyph::Unplug,
                tone: StatusTone::Danger,
                code,
                shape_hint: true,
            };
        }
        ConnectionStage::ConnectAccepted => {
            return StatusClass {
                kind: StatusKind::ConnectAccepted,
                glyph: StateGlyph::Clock,
                tone: StatusTone::Neutral,
                code,
                shape_hint: true,
            };
        }
        ConnectionStage::ConnectDecrypted => {
            return StatusClass {
                kind: StatusKind::ConnectDecrypted,
                glyph: StateGlyph::LockOpen,
                tone: StatusTone::Info,
                code,
                shape_hint: true,
            };
        }
        ConnectionStage::ConnectPassthrough => {
            return StatusClass {
                kind: StatusKind::ConnectPassthrough,
                glyph: StateGlyph::ShieldOff,
                tone: StatusTone::Neutral,
                code,
                shape_hint: true,
            };
        }
        ConnectionStage::None => {}
    }
    let Some(code) = code else {
        return if evidence.pending {
            StatusClass {
                kind: StatusKind::Pending,
                glyph: StateGlyph::Clock,
                tone: StatusTone::Neutral,
                code: None,
                shape_hint: false,
            }
        } else {
            StatusClass {
                kind: StatusKind::NoResponse,
                glyph: StateGlyph::CircleAlert,
                tone: StatusTone::Warning,
                code: None,
                shape_hint: true,
            }
        };
    };
    if evidence.transfer_failed {
        return StatusClass {
            kind: StatusKind::Interrupted,
            glyph: StateGlyph::TriangleAlert,
            tone: StatusTone::Warning,
            code: Some(code),
            shape_hint: true,
        };
    }
    let (kind, glyph, tone, shape_hint) = match code {
        101 => (
            StatusKind::SwitchingProtocols,
            StateGlyph::ArrowLeftRight,
            StatusTone::Info,
            false,
        ),
        100..=199 => (
            StatusKind::Informational,
            StateGlyph::CircleAlert,
            StatusTone::Info,
            false,
        ),
        200..=299 => (
            StatusKind::Success,
            StateGlyph::CircleCheck,
            StatusTone::Success,
            false,
        ),
        304 => (
            StatusKind::NotModified,
            StateGlyph::CircleCheck,
            StatusTone::Info,
            false,
        ),
        300..=399 => (
            StatusKind::Redirect,
            StateGlyph::CircleArrowRight,
            StatusTone::Info,
            false,
        ),
        400..=499 => (
            StatusKind::ClientError,
            StateGlyph::TriangleAlert,
            StatusTone::Warning,
            true,
        ),
        500..=599 => (
            StatusKind::ServerError,
            StateGlyph::CircleX,
            StatusTone::Danger,
            true,
        ),
        _ => (
            StatusKind::Unknown,
            StateGlyph::CircleAlert,
            StatusTone::Warning,
            true,
        ),
    };
    StatusClass {
        kind,
        glyph,
        tone,
        code: Some(code),
        shape_hint,
    }
}

/// Shared status for a tree bucket. A bucket only asserts a specific state
/// when every member agrees; mixed native CONNECT failures collapse to their
/// common stage without blaming a specific cause. Other mixed buckets return
/// `None` so the caller shows a neutral count.
pub fn common_status(classes: &[StatusClass]) -> Option<StatusClass> {
    let first = *classes.first()?;
    if classes.iter().all(|class| class.kind == first.kind) {
        let same_code = classes.iter().all(|class| class.code == first.code);
        return Some(StatusClass {
            code: if same_code { first.code } else { None },
            ..first
        });
    }
    let connect_failure = classes.iter().all(|class| {
        matches!(
            class.kind,
            StatusKind::ConnectClientTlsFailed | StatusKind::ConnectDialFailed
        )
    });
    connect_failure.then_some(StatusClass {
        kind: StatusKind::ConnectFailed,
        glyph: StateGlyph::TriangleAlert,
        tone: StatusTone::Danger,
        code: None,
        shape_hint: true,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DecodeEvidence {
    /// No decode result is known for this projection.
    #[default]
    Unknown,
    /// Explicit evidence that decoding succeeded (for example detail view).
    Decoded,
    /// Explicit evidence that decoding failed.
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContentEvidence {
    pub head_request: bool,
    /// CONNECT/TUNNEL records establish a tunnel rather than an HTTP body.
    pub no_body_request: bool,
    pub status_code: Option<u16>,
    pub truncated: bool,
    pub missing: bool,
    pub pending: bool,
    pub encoded: bool,
    pub decode: DecodeEvidence,
}

impl ContentEvidence {
    /// List projections carry `Measurement`, which cannot prove decoding.
    /// `encoded` only records that a transport encoding exists.
    pub fn from_measurement(
        method: Option<&str>,
        status_code: Option<u16>,
        measurement: &Measurement,
    ) -> Self {
        let method = method.unwrap_or_default();
        Self {
            head_request: method.eq_ignore_ascii_case("HEAD"),
            no_body_request: method.eq_ignore_ascii_case("CONNECT")
                || method.eq_ignore_ascii_case("TUNNEL"),
            status_code,
            truncated: measurement.truncated,
            missing: measurement.missing,
            pending: measurement.pending,
            encoded: measurement.encoded,
            decode: DecodeEvidence::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContentState {
    Unknown,
    NoBodyExpected,
    Pending,
    Truncated,
    Missing,
    Encoded,
    DecodeFailed,
    Decoded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ContentClass {
    pub state: ContentState,
    pub glyph: StateGlyph,
    pub tone: StatusTone,
    /// False for `Unknown`: unknown is never drawn as success.
    pub evidenced: bool,
}

/// Classify only evidenced content states. HEAD, CONNECT/TUNNEL, 1xx, 204, 205
/// and 304 carry no body and are never reported as missing or truncated.
/// Transport encoding is not proof of decoding, and `Braces` is never used as a
/// decode badge.
pub fn classify_content(evidence: &ContentEvidence) -> ContentClass {
    let no_body = evidence.head_request
        || evidence.no_body_request
        || matches!(evidence.status_code, Some(100..=199 | 204 | 205 | 304));
    if no_body {
        return ContentClass {
            state: ContentState::NoBodyExpected,
            glyph: StateGlyph::None,
            tone: StatusTone::Neutral,
            evidenced: true,
        };
    }
    if evidence.pending {
        return ContentClass {
            state: ContentState::Pending,
            glyph: StateGlyph::Clock,
            tone: StatusTone::Neutral,
            evidenced: true,
        };
    }
    if evidence.truncated {
        return ContentClass {
            state: ContentState::Truncated,
            glyph: StateGlyph::TriangleAlert,
            tone: StatusTone::Warning,
            evidenced: true,
        };
    }
    if evidence.missing {
        return ContentClass {
            state: ContentState::Missing,
            glyph: StateGlyph::EyeOff,
            tone: StatusTone::Warning,
            evidenced: true,
        };
    }
    match evidence.decode {
        DecodeEvidence::Failed => {
            return ContentClass {
                state: ContentState::DecodeFailed,
                glyph: StateGlyph::EyeOff,
                tone: StatusTone::Danger,
                evidenced: true,
            };
        }
        DecodeEvidence::Decoded => {
            return ContentClass {
                state: ContentState::Decoded,
                glyph: StateGlyph::Eye,
                tone: StatusTone::Success,
                evidenced: true,
            };
        }
        DecodeEvidence::Unknown => {}
    }
    if evidence.encoded {
        return ContentClass {
            state: ContentState::Encoded,
            glyph: StateGlyph::None,
            tone: StatusTone::Neutral,
            evidenced: true,
        };
    }
    ContentClass {
        state: ContentState::Unknown,
        glyph: StateGlyph::None,
        tone: StatusTone::Neutral,
        evidenced: false,
    }
}

/// Independent readout for the per-host HTTPS listener switch. It is computed
/// from saved settings and the running policy only, never from historical rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ListenerState {
    NotListed,
    Listed,
    RestartRequired,
    RemovedPendingRestart,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListenerEvidence {
    pub saved_listed: bool,
    /// `None` when the proxy is stopped or runtime policy is unknown.
    pub runtime_listed: Option<bool>,
}

pub fn classify_listener(evidence: ListenerEvidence) -> ListenerState {
    match (evidence.saved_listed, evidence.runtime_listed) {
        (true, None | Some(true)) => ListenerState::Listed,
        (true, Some(false)) => ListenerState::RestartRequired,
        (false, None | Some(false)) => ListenerState::NotListed,
        (false, Some(true)) => ListenerState::RemovedPendingRestart,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn proxy_record(
        method: &str,
        status: Option<u16>,
        inspection: Option<proxy::InspectionMode>,
        failure: Option<proxy::timing::Failure>,
        connection_id: Option<&str>,
    ) -> proxy::TrafficRecord {
        let id = "record-1";
        let mut headers = HashMap::new();
        headers.insert("X-Qianlier-Failure-Stage".into(), vec!["client-tls".into()]);
        headers.insert(
            "X-Qianlier-Tunnel-Error".into(),
            vec!["ConnectionRefused".into()],
        );
        headers.insert("X-Qianlier-Tls-Error".into(), vec!["alert".into()]);
        let network = failure.map(|failure| proxy::timing::NetworkTiming {
            failure: Some(failure),
            ..Default::default()
        });
        proxy::TrafficRecord {
            id: id.into(),
            request: proxy::RequestRecord {
                method: method.into(),
                uri: "https://example.test:443".into(),
                scheme: Some("https".into()),
                host: Some("example.test".into()),
                path: String::new(),
                query: None,
                headers: HashMap::new(),
                body: None,
                content_type: None,
                content_length: None,
            },
            response: status.map(|status_code| proxy::ResponseRecord {
                status_code,
                status_text: String::new(),
                headers,
                body: None,
                content_type: None,
                content_length: None,
                body_omitted: false,
            }),
            timing: proxy::TimingRecord {
                network: network.map(Box::new),
                start_time: 0,
                dns_end: None,
                connect_end: None,
                tls_end: None,
                request_time: None,
                ttfb: None,
                response_time: None,
                end_time: None,
                total_duration_ms: None,
            },
            metadata: proxy::MetadataRecord {
                source: proxy::TrafficSource::Proxy,
                client_addr: String::new(),
                server_addr: String::new(),
                tls_enabled: true,
                tls_version: None,
                cipher_suite: None,
                http_version: "HTTP/1.1".into(),
                tags: vec!["error".into(), "har-import".into()],
                notes: None,
                device_id: None,
                device_name: None,
                connection_id: connection_id.map(str::to_owned),
                tunnel_type: None,
                inspection_mode: inspection,
                replay_of: None,
                source_app: None,
            },
            ws_frame: None,
            ws_frames: Vec::new(),
        }
    }

    #[test]
    fn native_connect_stages_are_mutually_exclusive() {
        let accepted = proxy_record("CONNECT", Some(200), None, None, Some("record-1"));
        assert_eq!(
            ConnectionStage::from_proxy(&accepted),
            ConnectionStage::ConnectAccepted
        );
        let decrypted = proxy_record(
            "CONNECT",
            Some(200),
            Some(proxy::InspectionMode::HttpsMitm),
            None,
            Some("record-1"),
        );
        assert_eq!(
            ConnectionStage::from_proxy(&decrypted),
            ConnectionStage::ConnectDecrypted
        );
        let passthrough = proxy_record(
            "CONNECT",
            Some(200),
            Some(proxy::InspectionMode::TlsPassthrough),
            None,
            Some("record-1"),
        );
        assert_eq!(
            ConnectionStage::from_proxy(&passthrough),
            ConnectionStage::ConnectPassthrough
        );
        let tls_failed = proxy_record(
            "CONNECT",
            Some(525),
            None,
            Some(proxy::timing::Failure::ClientTls),
            Some("record-1"),
        );
        assert_eq!(
            ConnectionStage::from_proxy(&tls_failed),
            ConnectionStage::ConnectClientTlsFailed
        );
        let dial_failed = proxy_record(
            "CONNECT",
            Some(200),
            Some(proxy::InspectionMode::TlsPassthrough),
            Some(proxy::timing::Failure::Dial),
            Some("record-1"),
        );
        assert_eq!(
            ConnectionStage::from_proxy(&dial_failed),
            ConnectionStage::ConnectDialFailed
        );
        let inner_http = proxy_record("GET", Some(200), None, None, Some("record-1"));
        assert_eq!(
            ConnectionStage::from_proxy(&inner_http),
            ConnectionStage::None
        );
        let tunnel_gateway = proxy_record(
            "TUNNEL",
            Some(200),
            Some(proxy::InspectionMode::TlsPassthrough),
            None,
            None,
        );
        assert_eq!(
            ConnectionStage::from_proxy(&tunnel_gateway),
            ConnectionStage::None
        );
    }

    #[test]
    fn native_stage_ignores_headers_tags_tls_intent_and_empty_path() {
        let mut record = proxy_record("CONNECT", Some(525), None, None, None);
        record.metadata.tls_enabled = true;
        record.metadata.tags = vec!["error".into(), "har-import".into()];
        record.metadata.connection_id = Some("another-connection".into());
        assert_eq!(ConnectionStage::from_proxy(&record), ConnectionStage::None);
        let class = classify_status(StatusEvidence {
            stage: ConnectionStage::from_proxy(&record),
            status_code: record.response.as_ref().map(|r| r.status_code),
            transfer_failed: false,
            pending: false,
        });
        assert_eq!(class.kind, StatusKind::ServerError);
        assert_eq!(class.glyph, StateGlyph::CircleX);
        assert_eq!(class.tone, StatusTone::Danger);
        assert_eq!(class.code, Some(525));
    }

    #[test]
    fn har_round_trip_loses_native_stage_and_keeps_http_525_generic() {
        let original = proxy_record(
            "CONNECT",
            Some(525),
            None,
            Some(proxy::timing::Failure::ClientTls),
            Some("record-1"),
        );
        assert_eq!(
            ConnectionStage::from_proxy(&original),
            ConnectionStage::ConnectClientTlsFailed
        );
        let exported = proxy::har::export_har(&[&original]).expect("export");
        let imported = proxy::har::import_har(&exported)
            .expect("import")
            .into_iter()
            .next()
            .expect("one record");
        assert_eq!(
            ConnectionStage::from_proxy(&imported),
            ConnectionStage::None
        );
        let class = classify_status(StatusEvidence {
            stage: ConnectionStage::from_proxy(&imported),
            status_code: imported.response.as_ref().map(|r| r.status_code),
            transfer_failed: false,
            pending: false,
        });
        assert_eq!(class.kind, StatusKind::ServerError);
        assert_eq!(class.glyph, StateGlyph::CircleX);
        assert_eq!(class.code, Some(525));
    }

    #[test]
    fn summary_carries_native_stage_without_serializing_it() {
        let record = crate::model::traffic::TrafficRecord::Proxy(Box::new(proxy_record(
            "CONNECT",
            Some(525),
            None,
            Some(proxy::timing::Failure::ClientTls),
            Some("record-1"),
        )));
        let summary = crate::model::traffic::TrafficListRecord::from_record(&record);
        assert_eq!(
            summary.connection_stage,
            ConnectionStage::ConnectClientTlsFailed
        );
        let value = serde_json::to_value(&summary).expect("serialize");
        assert!(value.get("connectionStage").is_none());
        assert!(value.get("connection_stage").is_none());
    }

    #[test]
    fn status_table_covers_native_connect_and_http_states() {
        let cases = [
            (
                StatusEvidence {
                    stage: ConnectionStage::ConnectClientTlsFailed,
                    status_code: None,
                    transfer_failed: true,
                    pending: false,
                },
                StatusKind::ConnectClientTlsFailed,
                StateGlyph::ShieldAlert,
                StatusTone::Danger,
                None,
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::ConnectClientTlsFailed,
                    status_code: Some(525),
                    transfer_failed: false,
                    pending: false,
                },
                StatusKind::ConnectClientTlsFailed,
                StateGlyph::ShieldAlert,
                StatusTone::Danger,
                Some(525),
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::ConnectDialFailed,
                    status_code: Some(200),
                    transfer_failed: true,
                    pending: false,
                },
                StatusKind::ConnectDialFailed,
                StateGlyph::Unplug,
                StatusTone::Danger,
                Some(200),
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::ConnectAccepted,
                    status_code: Some(200),
                    transfer_failed: false,
                    pending: false,
                },
                StatusKind::ConnectAccepted,
                StateGlyph::Clock,
                StatusTone::Neutral,
                Some(200),
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::ConnectDecrypted,
                    status_code: Some(200),
                    transfer_failed: false,
                    pending: false,
                },
                StatusKind::ConnectDecrypted,
                StateGlyph::LockOpen,
                StatusTone::Info,
                Some(200),
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::ConnectPassthrough,
                    status_code: Some(200),
                    transfer_failed: false,
                    pending: false,
                },
                StatusKind::ConnectPassthrough,
                StateGlyph::ShieldOff,
                StatusTone::Neutral,
                Some(200),
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::None,
                    status_code: Some(101),
                    transfer_failed: false,
                    pending: false,
                },
                StatusKind::SwitchingProtocols,
                StateGlyph::ArrowLeftRight,
                StatusTone::Info,
                Some(101),
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::None,
                    status_code: Some(204),
                    transfer_failed: false,
                    pending: false,
                },
                StatusKind::Success,
                StateGlyph::CircleCheck,
                StatusTone::Success,
                Some(204),
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::None,
                    status_code: Some(304),
                    transfer_failed: false,
                    pending: false,
                },
                StatusKind::NotModified,
                StateGlyph::CircleCheck,
                StatusTone::Info,
                Some(304),
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::None,
                    status_code: Some(302),
                    transfer_failed: false,
                    pending: false,
                },
                StatusKind::Redirect,
                StateGlyph::CircleArrowRight,
                StatusTone::Info,
                Some(302),
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::None,
                    status_code: Some(404),
                    transfer_failed: false,
                    pending: false,
                },
                StatusKind::ClientError,
                StateGlyph::TriangleAlert,
                StatusTone::Warning,
                Some(404),
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::None,
                    status_code: Some(525),
                    transfer_failed: false,
                    pending: false,
                },
                StatusKind::ServerError,
                StateGlyph::CircleX,
                StatusTone::Danger,
                Some(525),
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::None,
                    status_code: Some(200),
                    transfer_failed: true,
                    pending: false,
                },
                StatusKind::Interrupted,
                StateGlyph::TriangleAlert,
                StatusTone::Warning,
                Some(200),
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::None,
                    status_code: None,
                    transfer_failed: false,
                    pending: true,
                },
                StatusKind::Pending,
                StateGlyph::Clock,
                StatusTone::Neutral,
                None,
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::None,
                    status_code: None,
                    transfer_failed: false,
                    pending: false,
                },
                StatusKind::NoResponse,
                StateGlyph::CircleAlert,
                StatusTone::Warning,
                None,
            ),
            (
                StatusEvidence {
                    stage: ConnectionStage::None,
                    status_code: Some(0),
                    transfer_failed: false,
                    pending: false,
                },
                StatusKind::Unknown,
                StateGlyph::CircleAlert,
                StatusTone::Warning,
                Some(0),
            ),
        ];
        for (evidence, kind, glyph, tone, code) in cases {
            let class = classify_status(evidence);
            assert_eq!(class.kind, kind, "{evidence:?}");
            assert_eq!(class.glyph, glyph, "{evidence:?}");
            assert_eq!(class.tone, tone, "{evidence:?}");
            assert_eq!(class.code, code, "{evidence:?}");
        }
        let not_modified = classify_status(StatusEvidence {
            stage: ConnectionStage::None,
            status_code: Some(304),
            ..Default::default()
        });
        assert_ne!(not_modified.glyph, StateGlyph::CircleArrowRight);
        let upgrade = classify_status(StatusEvidence {
            stage: ConnectionStage::None,
            status_code: Some(101),
            ..Default::default()
        });
        assert_ne!(upgrade.glyph, StateGlyph::Clock);
        let generic_525 = classify_status(StatusEvidence {
            stage: ConnectionStage::None,
            status_code: Some(525),
            ..Default::default()
        });
        assert_ne!(generic_525.glyph, StateGlyph::ShieldAlert);
    }

    #[test]
    fn bucket_status_only_claims_a_common_state() {
        let failed = classify_status(StatusEvidence {
            stage: ConnectionStage::ConnectClientTlsFailed,
            status_code: Some(525),
            ..Default::default()
        });
        let dial_failed = classify_status(StatusEvidence {
            stage: ConnectionStage::ConnectDialFailed,
            status_code: Some(200),
            ..Default::default()
        });
        let mixed_connect = common_status(&[failed, dial_failed]).expect("common stage");
        assert_eq!(mixed_connect.kind, StatusKind::ConnectFailed);
        assert_eq!(mixed_connect.glyph, StateGlyph::TriangleAlert);
        assert_eq!(mixed_connect.code, None);

        let not_found = classify_status(StatusEvidence {
            status_code: Some(404),
            ..Default::default()
        });
        let server_error = classify_status(StatusEvidence {
            status_code: Some(500),
            ..Default::default()
        });
        assert_eq!(common_status(&[not_found, server_error]), None);

        let same = common_status(&[failed, failed]).expect("same status");
        assert_eq!(same.kind, StatusKind::ConnectClientTlsFailed);
        assert_eq!(same.code, Some(525));
        let different_codes = common_status(&[
            not_found,
            classify_status(StatusEvidence {
                status_code: Some(403),
                ..Default::default()
            }),
        ])
        .expect("same kind");
        assert_eq!(different_codes.kind, StatusKind::ClientError);
        assert_eq!(different_codes.code, None);
        assert_eq!(common_status(&[]), None);
    }

    #[test]
    fn content_state_only_reports_evidenced_states() {
        let measurement = Measurement {
            truncated: true,
            missing: true,
            pending: false,
            encoded: true,
            ..Default::default()
        };
        for (method, status) in [
            (Some("HEAD"), Some(200)),
            (Some("CONNECT"), Some(200)),
            (Some("TUNNEL"), Some(200)),
            (Some("GET"), Some(204)),
            (Some("GET"), Some(205)),
            (Some("GET"), Some(304)),
            (Some("GET"), Some(103)),
        ] {
            let evidence = ContentEvidence::from_measurement(method, status, &measurement);
            let class = classify_content(&evidence);
            assert_eq!(
                class.state,
                ContentState::NoBodyExpected,
                "{method:?} {status:?}"
            );
            assert_eq!(class.glyph, StateGlyph::None);
            assert!(class.evidenced);
        }

        let unknown = classify_content(&ContentEvidence::from_measurement(
            Some("GET"),
            Some(200),
            &Measurement::default(),
        ));
        assert_eq!(unknown.state, ContentState::Unknown);
        assert!(!unknown.evidenced);

        let encoded = classify_content(&ContentEvidence::from_measurement(
            Some("GET"),
            Some(200),
            &Measurement {
                encoded: true,
                ..Default::default()
            },
        ));
        assert_eq!(encoded.state, ContentState::Encoded);
        assert_eq!(encoded.glyph, StateGlyph::None);

        let decoded = classify_content(&ContentEvidence {
            status_code: Some(200),
            encoded: true,
            decode: DecodeEvidence::Decoded,
            ..Default::default()
        });
        assert_eq!(decoded.state, ContentState::Decoded);
        assert_eq!(decoded.glyph, StateGlyph::Eye);

        let failed = classify_content(&ContentEvidence {
            status_code: Some(200),
            encoded: true,
            decode: DecodeEvidence::Failed,
            ..Default::default()
        });
        assert_eq!(failed.state, ContentState::DecodeFailed);
        assert_eq!(failed.glyph, StateGlyph::EyeOff);
        assert_eq!(failed.tone, StatusTone::Danger);

        let truncated = classify_content(&ContentEvidence {
            status_code: Some(200),
            truncated: true,
            ..Default::default()
        });
        assert_eq!(truncated.state, ContentState::Truncated);
        let missing = classify_content(&ContentEvidence {
            status_code: Some(200),
            missing: true,
            ..Default::default()
        });
        assert_eq!(missing.state, ContentState::Missing);
        let pending = classify_content(&ContentEvidence {
            status_code: Some(200),
            pending: true,
            ..Default::default()
        });
        assert_eq!(pending.state, ContentState::Pending);
    }

    #[test]
    fn listener_readout_is_independent_of_history_rows() {
        assert_eq!(
            classify_listener(ListenerEvidence {
                saved_listed: false,
                runtime_listed: None,
            }),
            ListenerState::NotListed
        );
        assert_eq!(
            classify_listener(ListenerEvidence {
                saved_listed: true,
                runtime_listed: None,
            }),
            ListenerState::Listed
        );
        assert_eq!(
            classify_listener(ListenerEvidence {
                saved_listed: true,
                runtime_listed: Some(true),
            }),
            ListenerState::Listed
        );
        assert_eq!(
            classify_listener(ListenerEvidence {
                saved_listed: true,
                runtime_listed: Some(false),
            }),
            ListenerState::RestartRequired
        );
        assert_eq!(
            classify_listener(ListenerEvidence {
                saved_listed: false,
                runtime_listed: Some(true),
            }),
            ListenerState::RemovedPendingRestart
        );
    }
}
