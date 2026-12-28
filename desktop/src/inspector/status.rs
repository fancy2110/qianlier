//! Desktop projection of the shared status table. List rows, tree buckets and
//! accessible names consume the same pure classification from the backend.
use super::Row;
use crate::Locale;
use qianlier::model::status::{
    ContentClass, ContentEvidence, ContentState, ListenerEvidence, ListenerState, StatusClass,
    StatusEvidence, StatusKind, classify_content, classify_listener, classify_status,
    common_status,
};

impl Row {
    /// Status class for a proxy row. Capture packets and group headings have
    /// no HTTP status of their own.
    pub(super) fn status_class(&self) -> Option<StatusClass> {
        (self.record_type == "Proxy").then(|| {
            classify_status(StatusEvidence {
                stage: self.connection_stage,
                status_code: self.status_code,
                transfer_failed: self.measurement.failure,
                pending: self.measurement.pending,
            })
        })
    }

    /// Finished native CONNECT state used by tree buckets. Pending Accepted
    /// and non-native rows (HAR imports, ordinary HTTP 525) return `None` so
    /// only finished native CONNECT rows aggregate. Derived from the same
    /// shared classification as list rows and accessible names.
    pub(super) fn tunnel_status(&self) -> Option<StatusClass> {
        let status = self.status_class()?;
        matches!(
            status.kind,
            StatusKind::ConnectClientTlsFailed
                | StatusKind::ConnectDialFailed
                | StatusKind::ConnectDecrypted
                | StatusKind::ConnectPassthrough
        )
        .then_some(status)
    }

    pub(super) fn content_class(&self) -> ContentClass {
        classify_content(&ContentEvidence::from_measurement(
            self.method.as_deref(),
            self.status_code,
            &self.measurement,
        ))
    }

    /// Accessible status phrase built from the same classification used for
    /// the visual glyph. Callers append the target and origin.
    pub(super) fn status_a11y(&self, locale: Locale) -> String {
        let Some(status) = self.status_class() else {
            return String::new();
        };
        let method = self.method.as_deref().unwrap_or("");
        let head = match (method.is_empty(), status.code) {
            (false, Some(code)) => format!("{method} {code}"),
            (false, None) => method.to_owned(),
            (true, Some(code)) => code.to_string(),
            (true, None) => String::new(),
        };
        let description = self.status_description(locale);
        if head.is_empty() {
            description
        } else if description.is_empty() {
            head
        } else {
            format!("{head} · {description}")
        }
    }

    /// Description only (failure stage, response kind, content note), without
    /// repeating the compact method/code head.
    pub(super) fn status_description(&self, locale: Locale) -> String {
        let Some(status) = self.status_class() else {
            return String::new();
        };
        let mut text = kind_description(status.kind, locale).to_owned();
        if let Some(note) = content_note(self.content_class().state, locale) {
            text.push_str(" · ");
            text.push_str(note);
        }
        text
    }
}

pub(super) fn kind_description(kind: StatusKind, locale: Locale) -> &'static str {
    match kind {
        StatusKind::ConnectClientTlsFailed => locale.text(
            "client TLS handshake failed at the local proxy; not decrypted",
            "客户端 TLS 握手失败（本地代理阶段，未解密）",
        ),
        StatusKind::ConnectDialFailed => locale.text(
            "upstream TCP connection failed (pass-through dial)",
            "上游 TCP 连接失败（直通拨号失败）",
        ),
        StatusKind::ConnectAccepted => locale.text("negotiating TLS", "正在协商 TLS"),
        StatusKind::ConnectDecrypted => locale.text(
            "decrypted; inner request or response not implied",
            "已解密；不代表已收到内层请求或响应",
        ),
        StatusKind::ConnectPassthrough => {
            locale.text("TLS pass-through; not decrypted", "TLS 透传；未解密")
        }
        StatusKind::ConnectFailed => locale.text(
            "native CONNECT failed; expand for causes",
            "原生 CONNECT 失败；展开查看具体原因",
        ),
        StatusKind::Success => locale.text("successful response", "响应成功"),
        StatusKind::NotModified => {
            locale.text("not modified; no body transferred", "资源未修改；无正文")
        }
        StatusKind::Redirect => locale.text("redirect", "重定向"),
        StatusKind::SwitchingProtocols => locale.text("protocol upgrade", "协议升级"),
        StatusKind::Informational => locale.text("informational response", "信息性响应"),
        StatusKind::ClientError => locale.text("client error", "客户端错误"),
        StatusKind::ServerError => locale.text("server error", "服务端错误"),
        StatusKind::Interrupted => locale.text("transfer interrupted", "传输中断"),
        StatusKind::NoResponse => locale.text("no response", "无响应"),
        StatusKind::Pending => locale.text("awaiting response", "等待响应"),
        StatusKind::Unknown => locale.text("unknown status", "未知状态"),
    }
}

/// Common status for a tree bucket, derived from the shared backend table.
/// A bucket only asserts a specific state when every member agrees; mixed
/// native CONNECT failures collapse to `ConnectFailed` without blaming one
/// cause, and other mixed buckets return `None`.
pub(super) fn bucket_status(classes: &[StatusClass]) -> Option<StatusClass> {
    common_status(classes)
}

/// Stable failure-stage code derived from the shared status classification.
/// Only native CONNECT failure stages are exposed; presentation labels and
/// localized copy never become part of a bucket key or stage readout.
pub(super) fn failure_stage(kind: StatusKind) -> Option<&'static str> {
    match kind {
        StatusKind::ConnectClientTlsFailed => Some("client-tls"),
        StatusKind::ConnectDialFailed => Some("upstream-connect"),
        _ => None,
    }
}

fn content_note(state: ContentState, locale: Locale) -> Option<&'static str> {
    match state {
        ContentState::Truncated => Some(locale.text("body truncated", "正文已截断")),
        ContentState::Missing => Some(locale.text("body not captured", "正文未采集")),
        ContentState::Pending => Some(locale.text("body still streaming", "正文传输中")),
        ContentState::Encoded => Some(locale.text(
            "content encoding present; decoding unknown",
            "存在内容编码，解码状态未知",
        )),
        ContentState::DecodeFailed => Some(locale.text("body decode failed", "正文解码失败")),
        ContentState::Decoded => Some(locale.text("body decoded", "正文已解码")),
        ContentState::Unknown | ContentState::NoBodyExpected => None,
    }
}

/// Group listening toggle state. Computed from saved settings and the running
/// policy only; historical rows never write back into it.
pub(super) fn listener_state(saved_listed: bool, runtime_listed: Option<bool>) -> ListenerState {
    classify_listener(ListenerEvidence {
        saved_listed,
        runtime_listed,
    })
}

pub(super) fn listener_pressed(state: ListenerState) -> bool {
    matches!(
        state,
        ListenerState::Listed | ListenerState::RestartRequired
    )
}

pub(super) fn listener_label(state: ListenerState, locale: Locale) -> &'static str {
    match state {
        ListenerState::NotListed => locale.text("Listen", "监听"),
        ListenerState::Listed => locale.text("Listed", "已加入"),
        ListenerState::RestartRequired => locale.text("Restart to apply", "需重启生效"),
        ListenerState::RemovedPendingRestart => locale.text("Removed · restart", "已移除 · 需重启"),
    }
}

pub(super) fn listener_a11y(state: ListenerState, host: &str, locale: Locale) -> String {
    let text = match state {
        ListenerState::NotListed => locale.text(
            "Not in HTTPS decryption allowlist",
            "未加入 HTTPS 解密白名单",
        ),
        ListenerState::Listed => locale.text(
            "In HTTPS decryption allowlist; applies to new connections",
            "已加入 HTTPS 解密白名单；仅影响新连接",
        ),
        ListenerState::RestartRequired => locale.text(
            "Saved in HTTPS decryption allowlist; restart the proxy to apply",
            "已保存到 HTTPS 解密白名单；需重启代理生效",
        ),
        ListenerState::RemovedPendingRestart => locale.text(
            "Removed from HTTPS decryption allowlist; restart the proxy to apply",
            "已从 HTTPS 解密白名单移除；需重启代理生效",
        ),
    };
    format!("{text} · {host}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use qianlier::model::measurement::Measurement;
    use qianlier::model::status::{ConnectionStage, StateGlyph, StatusTone};
    use std::collections::HashMap;

    fn row(method: &str, status: Option<u16>, stage: ConnectionStage) -> Row {
        Row {
            record_type: "Proxy".into(),
            method: Some(method.into()),
            status_code: status,
            connection_stage: stage,
            ..Default::default()
        }
    }

    fn assert_no_words(text: &str, words: &[&str]) {
        for word in words {
            assert!(!text.contains(word), "unexpected {word:?} in {text:?}");
        }
    }

    #[test]
    fn http_states_keep_method_and_exact_code_without_wrong_shapes() {
        let not_modified = row("GET", Some(304), ConnectionStage::None);
        let class = not_modified.status_class().expect("proxy status");
        assert_eq!(class.kind, StatusKind::NotModified);
        assert_eq!(class.glyph, StateGlyph::CircleCheck);
        assert_ne!(class.glyph, StateGlyph::CircleArrowRight);
        for locale in [Locale::En, Locale::ZhCn] {
            let text = not_modified.status_a11y(locale);
            assert!(text.contains("GET 304"), "{text}");
            assert_no_words(&text, &["redirect", "重定向", "重定向"]);
        }

        let upgrade = row("GET", Some(101), ConnectionStage::None);
        let class = upgrade.status_class().expect("proxy status");
        assert_eq!(class.kind, StatusKind::SwitchingProtocols);
        assert_eq!(class.glyph, StateGlyph::ArrowLeftRight);
        assert_ne!(class.glyph, StateGlyph::Clock);
        for locale in [Locale::En, Locale::ZhCn] {
            let text = upgrade.status_a11y(locale);
            assert!(text.contains("GET 101"), "{text}");
            assert_no_words(&text, &["waiting", "等待"]);
        }

        let no_content = row("GET", Some(204), ConnectionStage::None);
        assert_eq!(
            no_content.status_class().expect("status").kind,
            StatusKind::Success
        );
        assert_eq!(
            no_content.content_class().state,
            ContentState::NoBodyExpected
        );

        let http_525 = row("GET", Some(525), ConnectionStage::None);
        let class = http_525.status_class().expect("status");
        assert_eq!(class.kind, StatusKind::ServerError);
        assert_eq!(class.glyph, StateGlyph::CircleX);
        assert_ne!(class.glyph, StateGlyph::ShieldAlert);
        for locale in [Locale::En, Locale::ZhCn] {
            let text = http_525.status_a11y(locale);
            assert!(text.contains("GET 525"), "{text}");
            assert_no_words(&text, &["certificate", "root", "证书", "根证书", "TLS"]);
        }

        let no_response = row("GET", None, ConnectionStage::None);
        let class = no_response.status_class().expect("status");
        assert_eq!(class.kind, StatusKind::NoResponse);
        assert_eq!(class.glyph, StateGlyph::CircleAlert);

        let interrupted = Row {
            measurement: Measurement {
                failure: true,
                ..Default::default()
            },
            ..row("GET", Some(200), ConnectionStage::None)
        };
        let class = interrupted.status_class().expect("status");
        assert_eq!(class.kind, StatusKind::Interrupted);
        assert_eq!(class.tone, StatusTone::Warning);
        assert_ne!(class.tone, StatusTone::Success);
    }

    #[test]
    fn native_connect_states_are_distinct_and_safe_to_read() {
        let tls_failed = row(
            "CONNECT",
            Some(525),
            ConnectionStage::ConnectClientTlsFailed,
        );
        let class = tls_failed.status_class().expect("status");
        assert_eq!(class.kind, StatusKind::ConnectClientTlsFailed);
        assert_eq!(class.glyph, StateGlyph::ShieldAlert);
        assert_eq!(class.code, Some(525));
        for locale in [Locale::En, Locale::ZhCn] {
            let text = tls_failed.status_a11y(locale);
            assert!(text.contains("CONNECT 525"), "{text}");
            assert!(text.contains("TLS"), "{text}");
            assert_no_words(
                &text,
                &[
                    "certificate",
                    "root",
                    "rejected",
                    "success",
                    "证书",
                    "根证书",
                    "拒证",
                    "成功",
                ],
            );
        }

        let dial_failed = row("CONNECT", Some(200), ConnectionStage::ConnectDialFailed);
        let class = dial_failed.status_class().expect("status");
        assert_eq!(class.kind, StatusKind::ConnectDialFailed);
        assert_eq!(class.glyph, StateGlyph::Unplug);
        assert_eq!(class.tone, StatusTone::Danger);
        assert_eq!(class.code, Some(200));
        for locale in [Locale::En, Locale::ZhCn] {
            let text = dial_failed.status_a11y(locale);
            assert!(text.contains("CONNECT 200"), "{text}");
            assert_no_words(&text, &["success", "成功"]);
        }

        let accepted = row("CONNECT", Some(200), ConnectionStage::ConnectAccepted);
        let decrypted = row("CONNECT", Some(200), ConnectionStage::ConnectDecrypted);
        let passthrough = row("CONNECT", Some(200), ConnectionStage::ConnectPassthrough);
        assert_eq!(
            accepted.status_class().expect("status").glyph,
            StateGlyph::Clock
        );
        assert_eq!(
            decrypted.status_class().expect("status").glyph,
            StateGlyph::LockOpen
        );
        assert_eq!(
            passthrough.status_class().expect("status").glyph,
            StateGlyph::ShieldOff
        );
        let decrypted_text = decrypted.status_a11y(Locale::ZhCn);
        assert!(decrypted_text.contains("已解密"), "{decrypted_text}");
        assert_no_words(&decrypted_text, &["成功", "success"]);
        assert!(
            decrypted.status_class().expect("status").tone != StatusTone::Success,
            "decrypted does not imply an inner response"
        );
    }

    #[test]
    fn content_state_never_claims_success_without_evidence() {
        let head = Row {
            measurement: Measurement {
                truncated: true,
                missing: true,
                encoded: true,
                ..Default::default()
            },
            ..row("HEAD", Some(200), ConnectionStage::None)
        };
        for (method, status) in [("HEAD", 200), ("GET", 204), ("GET", 304)] {
            let sample = Row {
                measurement: Measurement {
                    truncated: true,
                    missing: true,
                    encoded: true,
                    ..Default::default()
                },
                ..row(method, Some(status), ConnectionStage::None)
            };
            assert_eq!(
                sample.content_class().state,
                ContentState::NoBodyExpected,
                "{method} {status}"
            );
            for locale in [Locale::En, Locale::ZhCn] {
                let text = sample.status_a11y(locale);
                assert_no_words(
                    &text,
                    &["truncated", "missing", "截断", "未采集", "error", "错误"],
                );
            }
        }
        assert_eq!(head.content_class().state, ContentState::NoBodyExpected);

        let encoded = Row {
            measurement: Measurement {
                encoded: true,
                ..Default::default()
            },
            ..row("GET", Some(200), ConnectionStage::None)
        };
        let class = encoded.content_class();
        assert_eq!(class.state, ContentState::Encoded);
        assert_eq!(class.glyph, StateGlyph::None);
        let text = encoded.status_a11y(Locale::ZhCn);
        assert!(text.contains("解码状态未知"), "{text}");
        assert_no_words(&text, &["已解码", "decoded"]);

        let unknown = row("GET", Some(200), ConnectionStage::None);
        let class = unknown.content_class();
        assert_eq!(class.state, ContentState::Unknown);
        assert!(!class.evidenced);
    }

    #[test]
    fn group_listener_readout_is_independent_of_rows() {
        let cases = [
            (
                listener_state(false, None),
                ListenerState::NotListed,
                false,
                "监听",
                "未加入 HTTPS 解密白名单",
            ),
            (
                listener_state(true, Some(true)),
                ListenerState::Listed,
                true,
                "已加入",
                "仅影响新连接",
            ),
            (
                listener_state(true, Some(false)),
                ListenerState::RestartRequired,
                true,
                "需重启生效",
                "需重启代理生效",
            ),
            (
                listener_state(false, Some(true)),
                ListenerState::RemovedPendingRestart,
                false,
                "已移除 · 需重启",
                "移除；需重启",
            ),
        ];
        for (state, expected, pressed, label, a11y) in cases {
            assert_eq!(state, expected);
            assert_eq!(listener_pressed(state), pressed);
            assert_eq!(listener_label(state, Locale::ZhCn), label);
            let text = listener_a11y(state, "example.test", Locale::ZhCn);
            assert!(text.contains(a11y), "{text}");
            assert!(text.contains("example.test"), "{text}");
        }
    }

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
                tags: vec!["error".into()],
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
    fn hot_and_cold_summaries_share_stage_and_classification() {
        let native = [
            proxy_record("CONNECT", Some(200), None, None, Some("record-1")),
            proxy_record(
                "CONNECT",
                Some(200),
                Some(proxy::InspectionMode::HttpsMitm),
                None,
                Some("record-1"),
            ),
            proxy_record(
                "CONNECT",
                Some(200),
                Some(proxy::InspectionMode::TlsPassthrough),
                None,
                Some("record-1"),
            ),
            proxy_record(
                "CONNECT",
                Some(525),
                None,
                Some(proxy::timing::Failure::ClientTls),
                Some("record-1"),
            ),
            proxy_record(
                "CONNECT",
                Some(200),
                Some(proxy::InspectionMode::TlsPassthrough),
                Some(proxy::timing::Failure::Dial),
                Some("record-1"),
            ),
            proxy_record("GET", Some(304), None, None, None),
            proxy_record("GET", Some(525), None, None, None),
        ];
        let mut records: Vec<proxy::TrafficRecord> = proxy::mock::create_mock_traffic_records()
            .into_iter()
            .collect();
        records.extend(native);
        for record in records {
            let model = qianlier::model::traffic::TrafficRecord::Proxy(Box::new(record));
            let hot = super::super::hot_summary(&model, false).expect("hot proxy row");
            let cold = super::super::cold_summary(
                &qianlier::model::traffic::TrafficListRecord::from_record(&model),
            );
            assert_eq!(hot.connection_stage, cold.connection_stage);
            assert_eq!(hot.status_class(), cold.status_class());
            assert_eq!(hot.content_class(), cold.content_class());
            for locale in [Locale::En, Locale::ZhCn] {
                assert_eq!(hot.status_a11y(locale), cold.status_a11y(locale));
            }
        }
    }

    #[test]
    fn har_import_does_not_keep_local_tls_diagnosis() {
        let original = proxy_record(
            "CONNECT",
            Some(525),
            None,
            Some(proxy::timing::Failure::ClientTls),
            Some("record-1"),
        );
        let exported = proxy::har::export_har(&[&original]).expect("export");
        let imported = proxy::har::import_har(&exported)
            .expect("import")
            .into_iter()
            .next()
            .expect("record");
        let model = qianlier::model::traffic::TrafficRecord::Proxy(Box::new(imported));
        let row = super::super::hot_summary(&model, false).expect("row");
        let class = row.status_class().expect("status");
        assert_eq!(class.kind, StatusKind::ServerError);
        assert_eq!(class.glyph, StateGlyph::CircleX);
        for locale in [Locale::En, Locale::ZhCn] {
            let text = row.status_a11y(locale);
            assert!(text.contains("525"), "{text}");
            assert_no_words(&text, &["certificate", "root", "证书", "根证书", "TLS"]);
        }
    }
}
