//! Structured SSL tab facts. Replaces the raw metadata dump with TLS-specific
//! fields and diagnostic response headers, showing explicit missing markers.
use super::overview::{
    self, CopyDetailsSource, Field, Section, Value, inspection_label, truncate_middle,
};
use super::*;
#[cfg(test)]
use gpui_kit::test::TestSupportExt;
use proxy::TrafficRecord;

const NAMED_DIAGNOSTIC_HEADERS: [&str; 8] = [
    "X-Qianlier-Alpn",
    "X-Qianlier-Alpn-Offered",
    "X-Qianlier-Sni-Match",
    "X-Qianlier-Failure-Stage",
    "X-Qianlier-Tls-Reason",
    "X-Qianlier-Tls-Error",
    "X-Qianlier-Tunnel",
    "X-Qianlier-Tunnel-Error",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SslView {
    pub(super) sections: Vec<Section>,
}

fn header_field(
    id: &str,
    label: &str,
    value: Option<String>,
    details_source: Option<CopyDetailsSource>,
) -> Field {
    let value = match value {
        Some(text) => {
            let display = truncate_middle(&text, 120);
            let hover = details_source.is_some() || display != text;
            Value::Copy {
                text,
                display,
                mono: true,
                hover,
                details_source,
            }
        }
        None => Value::Missing,
    };
    Field {
        id: id.to_owned(),
        label: label.to_owned(),
        value,
        full: false,
        edit_tab: None,
    }
}

fn raw_response_header(record: &TrafficRecord, name: &str) -> Option<String> {
    let response = record.response.as_ref()?;
    response
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, values)| values.join(", "))
}

fn tls_section(record: &TrafficRecord, locale: Locale) -> Section {
    let enabled = if record.metadata.tls_enabled {
        locale.text("Enabled", "已启用")
    } else {
        locale.text("Disabled", "未启用")
    };
    let version = record
        .metadata
        .tls_version
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| Value::Mono(value.to_owned()))
        .unwrap_or(Value::Missing);
    let cipher = record
        .metadata
        .cipher_suite
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| Value::Mono(value.to_owned()))
        .unwrap_or(Value::Missing);
    let inspection = match record.metadata.inspection_mode {
        Some(mode) => Value::Text(inspection_label(mode, locale).to_owned()),
        None => Value::Missing,
    };
    Section {
        id: "tls",
        title: locale.text("TLS connection", "TLS 连接").to_owned(),
        fields: vec![
            Field {
                id: "tls_enabled".into(),
                label: locale.text("TLS", "TLS").to_owned(),
                value: Value::Text(enabled.to_owned()),
                full: false,
                edit_tab: None,
            },
            Field {
                id: "tls_version".into(),
                label: locale.text("TLS version", "TLS 版本").to_owned(),
                value: version,
                full: false,
                edit_tab: None,
            },
            Field {
                id: "cipher_suite".into(),
                label: locale.text("Cipher suite", "密码套件").to_owned(),
                value: cipher,
                full: false,
                edit_tab: None,
            },
            Field {
                id: "inspection_mode".into(),
                label: locale.text("Inspection mode", "解析模式").to_owned(),
                value: inspection,
                full: false,
                edit_tab: None,
            },
        ],
    }
}

fn diagnostics_section(record: &TrafficRecord, locale: Locale) -> Section {
    use qianlier::model::status::ConnectionStage;

    let stage = ConnectionStage::from_proxy(record);
    let (stage_label, trusted_tls_failure, trusted_dial_failure) = match stage {
        ConnectionStage::ConnectClientTlsFailed => {
            (locale.text("Client TLS", "客户端 TLS"), true, false)
        }
        ConnectionStage::ConnectDialFailed => {
            (locale.text("Upstream connect", "上游连接"), false, true)
        }
        _ => ("", false, false),
    };
    let raw_header_label =
        |en: &str, zh: &str, header: &str| format!("{} · {header}", locale.text(en, zh),);
    let raw = |id: &str,
               en: &str,
               zh: &str,
               header: &'static str,
               details_source: Option<CopyDetailsSource>| {
        header_field(
            id,
            &raw_header_label(en, zh, header),
            raw_response_header(record, header),
            details_source,
        )
    };
    let local = |id: &str,
                 en: &str,
                 zh: &str,
                 header: &'static str,
                 details_source: Option<CopyDetailsSource>,
                 trusted: bool| {
        if trusted {
            header_field(
                id,
                locale.text(en, zh),
                raw_response_header(record, header),
                details_source,
            )
        } else {
            raw(
                id,
                "Unverified response header",
                "未经本地验证的响应头原文",
                header,
                details_source.map(|_| CopyDetailsSource::UnverifiedResponseHeader { header }),
            )
        }
    };
    let stage_value = if trusted_tls_failure || trusted_dial_failure {
        Value::Text(stage_label.to_owned())
    } else {
        Value::Missing
    };
    let missing_or_raw = |id: &str,
                          en: &str,
                          zh: &str,
                          header: &'static str,
                          details_source: Option<CopyDetailsSource>,
                          trusted: bool| {
        let value = raw_response_header(record, header);
        if trusted && value.is_none() {
            Field {
                id: id.to_owned(),
                label: locale.text(en, zh).to_owned(),
                value: Value::Text(locale.text("Not recorded", "未记录").to_owned()),
                full: false,
                edit_tab: None,
            }
        } else {
            local(id, en, zh, header, details_source, trusted)
        }
    };
    Section {
        id: "diagnostics",
        title: locale.text("TLS diagnostics", "TLS 诊断").to_owned(),
        fields: vec![
            raw(
                "alpn",
                "Unverified response header",
                "未经本地验证的响应头原文",
                "X-Qianlier-Alpn",
                None,
            ),
            raw(
                "alpn_offered",
                "Unverified response header",
                "未经本地验证的响应头原文",
                "X-Qianlier-Alpn-Offered",
                None,
            ),
            raw(
                "sni_match",
                "Unverified response header",
                "未经本地验证的响应头原文",
                "X-Qianlier-Sni-Match",
                None,
            ),
            Field {
                id: "failure_stage".into(),
                label: locale.text("Failure stage", "失败阶段").to_owned(),
                value: stage_value,
                full: false,
                edit_tab: None,
            },
            missing_or_raw(
                "tls_reason",
                "Local client TLS reason",
                "本地客户端 TLS 原因",
                "X-Qianlier-Tls-Reason",
                None,
                trusted_tls_failure,
            ),
            missing_or_raw(
                "tls_error",
                "Local client TLS error",
                "本地客户端 TLS 错误",
                "X-Qianlier-Tls-Error",
                Some(CopyDetailsSource::LocalClientTls),
                trusted_tls_failure,
            ),
            raw(
                "tunnel",
                "Unverified response header",
                "未经本地验证的响应头原文",
                "X-Qianlier-Tunnel",
                None,
            ),
            missing_or_raw(
                "tunnel_error",
                "Local upstream connect error",
                "本地上游连接错误",
                "X-Qianlier-Tunnel-Error",
                None,
                trusted_dial_failure,
            ),
        ],
    }
}

fn other_diagnostics_section(record: &TrafficRecord, locale: Locale) -> Option<Section> {
    let response = record.response.as_ref()?;
    let mut entries = response
        .headers
        .iter()
        .filter(|(key, _)| {
            let lower = key.to_ascii_lowercase();
            lower.starts_with("x-qianlier-")
                && !NAMED_DIAGNOSTIC_HEADERS
                    .iter()
                    .any(|named| named.eq_ignore_ascii_case(key))
        })
        .collect::<Vec<_>>();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    let fields = entries
        .into_iter()
        .filter_map(|(key, values)| {
            let joined = values
                .iter()
                .map(|value| value.trim())
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            if joined.is_empty() {
                return None;
            }
            let display = truncate_middle(&joined, 120);
            let hover = display != joined;
            Some(Field {
                id: format!("header-{}", key.to_ascii_lowercase()),
                label: key.clone(),
                value: Value::Copy {
                    text: joined,
                    display,
                    mono: true,
                    hover,
                    details_source: None,
                },
                full: false,
                edit_tab: None,
            })
        })
        .collect::<Vec<_>>();
    (!fields.is_empty()).then(|| Section {
        id: "other",
        title: locale
            .text("Other diagnostic headers", "其他诊断头")
            .to_owned(),
        fields,
    })
}

pub(super) fn build_ssl(record: &TrafficRecord, locale: Locale) -> SslView {
    let mut sections = vec![
        tls_section(record, locale),
        diagnostics_section(record, locale),
    ];
    if let Some(section) = other_diagnostics_section(record, locale) {
        sections.push(section);
    }
    SslView { sections }
}

impl Workspace {
    pub(super) fn ssl_view(
        &self,
        width: Pixels,
        w: &Window,
        details_focus: Option<&FocusHandle>,
        cx: &mut Cx,
    ) -> AnyElement {
        let locale = self.locale();
        let narrow = width < w.rem_size() * 43.;
        let Some(record) = self
            .ins
            .record
            .as_deref()
            .and_then(qianlier::model::traffic::TrafficRecord::as_proxy)
        else {
            return div().into_any_element();
        };
        let view = build_ssl(record, locale);
        let content =
            overview::render_sections(&view.sections, "ssl", narrow, locale, details_focus, cx);
        let scroller = div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scrollbar()
            .p_3()
            .child(content);
        let scroll = div()
            .id("ssl-scroll")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(scroller);
        #[cfg(test)]
        let scroll = scroll.test_support();
        scroll.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{SslView, build_ssl};
    use crate::Locale;
    use crate::inspector::overview::{CopyDetailsSource, Section, Value};
    use proxy::TrafficRecord;

    fn fixture(key: &str) -> TrafficRecord {
        let scenario = proxy::fixtures::scenario(key).expect("scenario");
        proxy::mock::scenario_to_record(&scenario, 0)
    }

    fn section<'a>(view: &'a SslView, id: &str) -> &'a Section {
        view.sections
            .iter()
            .find(|section| section.id == id)
            .unwrap_or_else(|| panic!("missing section {id}"))
    }

    fn field<'a>(section: &'a Section, id: &str) -> &'a crate::inspector::overview::Field {
        section
            .fields
            .iter()
            .find(|field| field.id == id)
            .unwrap_or_else(|| panic!("missing field {id}"))
    }

    #[test]
    fn ssl_facts_show_values_and_explicit_missing_markers() {
        let record = fixture("connect-passthrough");
        let zh = build_ssl(&record, Locale::ZhCn);
        let ids = zh
            .sections
            .iter()
            .map(|section| section.id)
            .collect::<Vec<_>>();
        assert_eq!(ids, ["tls", "diagnostics"]);
        let tls = section(&zh, "tls");
        assert_eq!(tls.title, "TLS 连接");
        assert_eq!(
            field(tls, "tls_enabled").value,
            Value::Text("已启用".into())
        );
        assert_eq!(
            field(tls, "tls_version").value,
            Value::Mono("TLS 1.3".into())
        );
        assert_eq!(
            field(tls, "cipher_suite").value,
            Value::Mono("TLS13_AES_128_GCM_SHA256".into())
        );
        assert_eq!(field(tls, "inspection_mode").value, Value::Missing);

        let diagnostics = section(&zh, "diagnostics");
        assert_eq!(diagnostics.title, "TLS 诊断");
        for id in [
            "alpn",
            "alpn_offered",
            "sni_match",
            "failure_stage",
            "tls_reason",
            "tls_error",
            "tunnel",
            "tunnel_error",
        ] {
            assert_eq!(
                field(diagnostics, id).value,
                Value::Missing,
                "{id} must be explicit"
            );
        }

        let en = build_ssl(&record, Locale::En);
        assert_eq!(section(&en, "tls").title, "TLS connection");
        assert_eq!(
            field(section(&en, "tls"), "tls_enabled").value,
            Value::Text("Enabled".into())
        );
        assert_eq!(section(&en, "diagnostics").title, "TLS diagnostics");
    }

    #[test]
    fn ssl_disabled_tls_marks_missing_fields() {
        let record = fixture("http-json-200");
        let zh = build_ssl(&record, Locale::ZhCn);
        let tls = section(&zh, "tls");
        assert_eq!(
            field(tls, "tls_enabled").value,
            Value::Text("未启用".into())
        );
        assert_eq!(field(tls, "tls_version").value, Value::Missing);
        assert_eq!(field(tls, "cipher_suite").value, Value::Missing);
        assert_eq!(field(tls, "inspection_mode").value, Value::Missing);
        let en = build_ssl(&record, Locale::En);
        assert_eq!(
            field(section(&en, "tls"), "tls_enabled").value,
            Value::Text("Disabled".into())
        );
    }

    #[test]
    fn diagnostics_keep_values_copyable_and_error_details_expandable() {
        let mut record = fixture("connect-passthrough");
        record.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
            failure: Some(proxy::timing::Failure::ClientTls),
            ..Default::default()
        }));
        record.metadata.inspection_mode = Some(proxy::InspectionMode::HttpsMitm);
        let long_error = format!("{}tail", "alert received ".repeat(12));
        let headers = &mut record.response.as_mut().expect("response").headers;
        headers.insert("X-Qianlier-Alpn".into(), vec!["h2".into()]);
        headers.insert(
            "X-Qianlier-Alpn-Offered".into(),
            vec!["h2, http/1.1".into()],
        );
        headers.insert("X-Qianlier-Sni-Match".into(), vec!["true".into()]);
        headers.insert("X-Qianlier-Failure-Stage".into(), vec!["client-tls".into()]);
        headers.insert("X-Qianlier-Tls-Reason".into(), vec!["UnknownCA".into()]);
        headers.insert("X-Qianlier-Tls-Error".into(), vec![long_error.clone()]);
        headers.insert(
            "X-Qianlier-Tunnel".into(),
            vec!["Tunnel relayed without decryption".into()],
        );
        headers.insert(
            "X-Qianlier-Tunnel-Error".into(),
            vec!["ConnectionReset".into()],
        );
        headers.insert("X-Qianlier-Connect-Status".into(), vec!["200".into()]);
        headers.insert("x-qianlier-extra".into(), vec!["extra-value".into()]);
        let zh = build_ssl(&record, Locale::ZhCn);
        assert_eq!(
            field(section(&zh, "tls"), "inspection_mode").value,
            Value::Text("HTTPS 解密".into())
        );
        let diagnostics = section(&zh, "diagnostics");
        assert_eq!(
            field(diagnostics, "alpn").value,
            Value::Copy {
                text: "h2".into(),
                display: "h2".into(),
                mono: true,
                hover: false,
                details_source: None,
            }
        );
        assert_eq!(
            field(diagnostics, "alpn_offered").value,
            Value::Copy {
                text: "h2, http/1.1".into(),
                display: "h2, http/1.1".into(),
                mono: true,
                hover: false,
                details_source: None,
            }
        );
        assert_eq!(
            field(diagnostics, "sni_match").value,
            Value::Copy {
                text: "true".into(),
                display: "true".into(),
                mono: true,
                hover: false,
                details_source: None,
            }
        );
        assert_eq!(
            field(diagnostics, "failure_stage").value,
            Value::Text("客户端 TLS".into())
        );
        assert_eq!(
            field(diagnostics, "tls_reason").value,
            Value::Copy {
                text: "UnknownCA".into(),
                display: "UnknownCA".into(),
                mono: true,
                hover: false,
                details_source: None,
            }
        );
        match &field(diagnostics, "tls_error").value {
            Value::Copy {
                text,
                display,
                mono,
                hover,
                details_source,
            } => {
                assert_eq!(text, &long_error);
                assert_ne!(display, text);
                assert!(display.contains('…'));
                assert!(*mono && *hover && details_source.is_some());
            }
            other => panic!("unexpected tls error {other:?}"),
        }
        assert_eq!(
            field(diagnostics, "tunnel").value,
            Value::Copy {
                text: "Tunnel relayed without decryption".into(),
                display: "Tunnel relayed without decryption".into(),
                mono: true,
                hover: false,
                details_source: None,
            }
        );
        assert_eq!(
            field(diagnostics, "tunnel_error").value,
            Value::Copy {
                text: "ConnectionReset".into(),
                display: "ConnectionReset".into(),
                mono: true,
                hover: false,
                details_source: None,
            }
        );

        let other = section(&zh, "other");
        let labels = other
            .fields
            .iter()
            .map(|field| field.label.as_str())
            .collect::<Vec<_>>();
        assert_eq!(labels, ["X-Qianlier-Connect-Status", "x-qianlier-extra"]);
        assert_eq!(
            field(other, "header-x-qianlier-extra").value,
            Value::Copy {
                text: "extra-value".into(),
                display: "extra-value".into(),
                mono: true,
                hover: false,
                details_source: None,
            }
        );

        // The SSL tab never dumps full metadata (notes, tags, keys).
        for section in &zh.sections {
            for field in &section.fields {
                assert!(
                    !matches!(field.id.as_str(), "notes" | "tags" | "private_key" | "key"),
                    "metadata field {} leaked into SSL tab",
                    field.id
                );
            }
        }
    }

    #[test]
    fn imported_http_diagnostic_headers_remain_viewable_without_local_attribution() {
        let mut record = fixture("http-json-200");
        record.metadata.source = proxy::TrafficSource::Capture;
        let response = record.response.as_mut().expect("response");
        response.status_code = 525;
        response.headers.insert(
            "X-Qianlier-Tls-Error".into(),
            vec!["  origin supplied diagnostic-looking text  ".into()],
        );
        response
            .headers
            .insert("X-Qianlier-Failure-Stage".into(), vec!["client-tls".into()]);
        let view = build_ssl(&record, Locale::En);
        assert_eq!(
            field(section(&view, "diagnostics"), "failure_stage").value,
            Value::Missing,
            "status 525 and a same-named header do not establish a local stage"
        );
        assert!(
            field(section(&view, "diagnostics"), "tls_error")
                .label
                .starts_with("Unverified response header"),
            "{}",
            field(section(&view, "diagnostics"), "tls_error").label
        );
        assert_eq!(
            field(section(&view, "diagnostics"), "tls_error").value,
            Value::Copy {
                text: "  origin supplied diagnostic-looking text  ".into(),
                display: "  origin supplied diagnostic-looking text  ".into(),
                mono: true,
                hover: true,
                details_source: Some(CopyDetailsSource::UnverifiedResponseHeader {
                    header: "X-Qianlier-Tls-Error",
                }),
            }
        );
    }

    #[test]
    fn native_client_tls_and_dial_failures_show_stage_without_response_headers() {
        for (failure, expected) in [
            (proxy::timing::Failure::ClientTls, "Client TLS"),
            (proxy::timing::Failure::Dial, "Upstream connect"),
        ] {
            let mut record = fixture("connect-passthrough");
            record.response = None;
            record.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
                failure: Some(failure),
                ..Default::default()
            }));
            let view = build_ssl(&record, Locale::En);
            let diagnostics = section(&view, "diagnostics");
            assert_eq!(
                field(diagnostics, "failure_stage").value,
                Value::Text(expected.into())
            );
            match failure {
                proxy::timing::Failure::ClientTls => {
                    assert_eq!(
                        field(diagnostics, "tls_reason").value,
                        Value::Text("Not recorded".into())
                    );
                    assert_eq!(
                        field(diagnostics, "tls_error").value,
                        Value::Text("Not recorded".into())
                    );
                }
                proxy::timing::Failure::Dial => assert_eq!(
                    field(diagnostics, "tunnel_error").value,
                    Value::Text("Not recorded".into())
                ),
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn imported_har_525_with_diagnostic_lookalikes_stays_unverified() {
        let json = r#"{"log":{"version":"1.2","entries":[{"startedDateTime":"2026-12-30T00:00:00Z","time":1,"request":{"method":"GET","url":"https://origin.example/","httpVersion":"HTTP/1.1","headers":[]},"response":{"status":525,"statusText":"TLS failure","httpVersion":"HTTP/1.1","headers":[{"name":"X-Qianlier-Failure-Stage","value":"client-tls"},{"name":"X-Qianlier-Tls-Error","value":"imported raw error"}],"content":{"size":0,"mimeType":"text/plain"}},"timings":{"send":0,"wait":1,"receive":0,"blocked":0,"dns":-1,"connect":-1,"ssl":-1}}]}}"#;
        let records = proxy::har::import_har(json).expect("valid in-memory HAR");
        let record = records.first().expect("one HAR record");
        let view = build_ssl(record, Locale::En);
        let diagnostics = section(&view, "diagnostics");
        assert_eq!(field(diagnostics, "failure_stage").value, Value::Missing);
        assert!(
            field(diagnostics, "tls_error")
                .label
                .starts_with("Unverified response header"),
            "{}",
            field(diagnostics, "tls_error").label
        );
        assert!(matches!(
            &field(diagnostics, "tls_error").value,
            Value::Copy {
                text,
                details_source: Some(CopyDetailsSource::UnverifiedResponseHeader {
                    header: "X-Qianlier-Tls-Error",
                }),
                ..
            } if text == "imported raw error"
        ));
    }
}
