#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WsRecordKind {
    WebSocket,
    Http,
    WaitingForResponse,
    IncompleteSwitchingProtocols,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WsProtocolFacts<'a> {
    pub http_version: &'a str,
    pub method: &'a str,
    pub status: Option<u16>,
    pub has_legacy_frame: bool,
    pub frame_count: usize,
    pub request_upgrade_websocket: bool,
    pub response_upgrade_websocket: bool,
}

pub(crate) fn classify_ws_record(facts: WsProtocolFacts<'_>) -> WsRecordKind {
    if facts.has_legacy_frame
        || facts.frame_count > 0
        || facts.http_version.eq_ignore_ascii_case("websocket")
        || facts.method.eq_ignore_ascii_case("WS-FRAME")
        || (facts.status == Some(101)
            && facts.request_upgrade_websocket
            && facts.response_upgrade_websocket)
    {
        return WsRecordKind::WebSocket;
    }

    if facts.http_version.starts_with("HTTP/")
        && !facts.method.eq_ignore_ascii_case("WS-FRAME")
        && facts.status.is_some_and(|status| status != 101)
    {
        return WsRecordKind::Http;
    }

    if facts.status == Some(101) {
        return WsRecordKind::IncompleteSwitchingProtocols;
    }

    if facts.status.is_none() && facts.request_upgrade_websocket {
        return WsRecordKind::WaitingForResponse;
    }

    WsRecordKind::Unknown
}

pub(crate) fn selected_tab_after_detail(tab: usize, kind: WsRecordKind) -> usize {
    if tab == 5 && kind == WsRecordKind::Http {
        2
    } else {
        tab
    }
}

pub(crate) fn accepts_detail_result(
    selected_id: &str,
    current_request: u64,
    result_id: &str,
    result_request: u64,
) -> bool {
    selected_id == result_id && current_request == result_request
}

pub(crate) fn refresh_tab_after_record(
    current_tab: usize,
    manually_selected: bool,
    selected_id: &str,
    selection_epoch: u64,
    result_id: &str,
    result_epoch: u64,
    kind: WsRecordKind,
) -> usize {
    if manually_selected || selected_id != result_id || selection_epoch != result_epoch {
        current_tab
    } else {
        selected_tab_after_detail(current_tab, kind)
    }
}

pub(crate) fn frame_line(sequence: u64, from_client: bool, kind: &str, bytes: u64) -> String {
    let direction = if from_client { "C → S" } else { "S → C" };
    format!("#{sequence}  {direction}  {kind}  {bytes} B\n")
}

pub(crate) fn empty_page_message(kind: WsRecordKind, locale: crate::Locale) -> &'static str {
    match kind {
        WsRecordKind::WebSocket => locale.text(
            "WebSocket upgrade confirmed; no frames were recorded.",
            "WebSocket 已确认升级；没有已记录的帧。",
        ),
        WsRecordKind::Http => locale.text(
            "WebSocket details do not apply to this HTTP session. You can still open this page manually.",
            "此 HTTP 会话不适用 WebSocket 详情；你仍可手动打开此页查看说明。",
        ),
        WsRecordKind::WaitingForResponse => locale.text(
            "WebSocket upgrade was requested; the final HTTP response is not available yet.",
            "已请求 WebSocket 升级；最终 HTTP 响应尚未到达。",
        ),
        WsRecordKind::IncompleteSwitchingProtocols => locale.text(
            "Received status 101 without enough WebSocket upgrade evidence to confirm the protocol.",
            "收到 101 状态，但缺少足够的 WebSocket 升级证据来确认协议。",
        ),
        WsRecordKind::Unknown => locale.text(
            "No recorded evidence confirms a WebSocket upgrade.",
            "没有已记录的证据可确认 WebSocket 升级。",
        ),
    }
}

pub(crate) fn kind_for_record(record: &proxy::TrafficRecord) -> WsRecordKind {
    let header_has_value =
        |headers: &std::collections::HashMap<String, Vec<String>>, name: &str, expected: &str| {
            headers.iter().any(|(key, values)| {
                key.eq_ignore_ascii_case(name)
                    && values.iter().any(|value| {
                        value
                            .split(',')
                            .any(|part| part.trim().eq_ignore_ascii_case(expected))
                    })
            })
        };
    let request_upgrade_websocket =
        header_has_value(&record.request.headers, "upgrade", "websocket")
            && header_has_value(&record.request.headers, "connection", "upgrade");
    let response_upgrade_websocket = record.response.as_ref().is_some_and(|response| {
        header_has_value(&response.headers, "upgrade", "websocket")
            && header_has_value(&response.headers, "connection", "upgrade")
    });
    classify_ws_record(WsProtocolFacts {
        http_version: &record.metadata.http_version,
        method: &record.request.method,
        status: record
            .response
            .as_ref()
            .map(|response| response.status_code),
        has_legacy_frame: record.ws_frame.is_some(),
        frame_count: record.ws_frames.len(),
        request_upgrade_websocket,
        response_upgrade_websocket,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> WsProtocolFacts<'static> {
        WsProtocolFacts {
            http_version: "HTTP/1.1",
            method: "GET",
            status: Some(101),
            has_legacy_frame: false,
            frame_count: 0,
            request_upgrade_websocket: false,
            response_upgrade_websocket: false,
        }
    }

    #[test]
    fn distinguishes_zero_byte_frame_from_no_recorded_frames() {
        let zero_byte_frame = WsProtocolFacts {
            frame_count: 1,
            ..facts()
        };
        let upgraded_without_frames = WsProtocolFacts {
            http_version: "WebSocket",
            status: Some(101),
            ..facts()
        };
        assert_eq!(classify_ws_record(zero_byte_frame), WsRecordKind::WebSocket);
        assert_eq!(
            classify_ws_record(upgraded_without_frames),
            WsRecordKind::WebSocket
        );
    }

    #[test]
    fn accepts_both_old_single_frame_and_plural_frame_sources() {
        assert_eq!(
            classify_ws_record(WsProtocolFacts {
                has_legacy_frame: true,
                ..facts()
            }),
            WsRecordKind::WebSocket
        );
        assert_eq!(
            classify_ws_record(WsProtocolFacts {
                frame_count: 2,
                ..facts()
            }),
            WsRecordKind::WebSocket
        );
    }

    #[test]
    fn requires_upgrade_evidence_in_addition_to_status_101() {
        assert_eq!(
            classify_ws_record(facts()),
            WsRecordKind::IncompleteSwitchingProtocols
        );
        assert_eq!(
            classify_ws_record(WsProtocolFacts {
                request_upgrade_websocket: true,
                response_upgrade_websocket: true,
                ..facts()
            }),
            WsRecordKind::WebSocket
        );
    }

    #[test]
    fn identifies_http_from_protocol_method_and_non_upgrade_response() {
        assert_eq!(
            classify_ws_record(WsProtocolFacts {
                status: Some(200),
                ..facts()
            }),
            WsRecordKind::Http
        );
        assert_eq!(selected_tab_after_detail(5, WsRecordKind::Http), 2);
        assert_eq!(selected_tab_after_detail(5, WsRecordKind::WebSocket), 5);
        assert_eq!(selected_tab_after_detail(5, WsRecordKind::Unknown), 5);
    }

    #[test]
    fn distinguishes_requested_upgrade_waiting_from_incomplete_101() {
        assert_eq!(
            classify_ws_record(WsProtocolFacts {
                status: None,
                request_upgrade_websocket: true,
                ..facts()
            }),
            WsRecordKind::WaitingForResponse
        );
        assert_eq!(
            classify_ws_record(facts()),
            WsRecordKind::IncompleteSwitchingProtocols
        );
        assert_eq!(
            empty_page_message(WsRecordKind::WaitingForResponse, crate::Locale::En),
            "WebSocket upgrade was requested; the final HTTP response is not available yet."
        );
    }

    #[test]
    fn a_to_b_to_c_resets_protocol_selection_only_for_known_http() {
        let mut tab = 5;
        tab = selected_tab_after_detail(tab, WsRecordKind::WebSocket);
        assert_eq!(tab, 5);
        tab = selected_tab_after_detail(tab, WsRecordKind::WebSocket);
        assert_eq!(tab, 5);
        tab = selected_tab_after_detail(tab, WsRecordKind::Http);
        assert_eq!(tab, 2);
        assert_eq!(selected_tab_after_detail(5, WsRecordKind::Http), 2);
    }

    #[test]
    fn terminal_refresh_routes_waiting_http_but_respects_manual_tabs_and_stale_objects() {
        let waiting = WsProtocolFacts {
            status: None,
            request_upgrade_websocket: true,
            ..facts()
        };
        let rejected = WsProtocolFacts {
            status: Some(400),
            request_upgrade_websocket: true,
            ..facts()
        };
        assert_eq!(
            classify_ws_record(waiting),
            WsRecordKind::WaitingForResponse
        );
        assert_eq!(classify_ws_record(rejected), WsRecordKind::Http);
        assert_eq!(
            refresh_tab_after_record(5, false, "A", 4, "A", 4, WsRecordKind::Http),
            2
        );
        assert_eq!(
            refresh_tab_after_record(5, true, "A", 4, "A", 4, WsRecordKind::Http),
            5
        );
        assert_eq!(
            refresh_tab_after_record(5, false, "A", 4, "A", 4, WsRecordKind::WebSocket),
            5
        );
        assert_eq!(
            refresh_tab_after_record(5, false, "B", 5, "A", 4, WsRecordKind::Http),
            5
        );
        assert_eq!(
            refresh_tab_after_record(5, false, "A", 5, "A", 4, WsRecordKind::Http),
            5
        );
    }

    #[test]
    fn stale_and_same_id_old_generation_results_are_rejected() {
        assert!(!accepts_detail_result("B", 8, "A", 7));
        assert!(!accepts_detail_result("B", 8, "B", 7));
        assert!(accepts_detail_result("B", 8, "B", 8));
    }

    #[test]
    fn one_zero_byte_frame_keeps_its_direction_type_and_count() {
        assert_eq!(frame_line(4, true, "Ping", 0), "#4  C → S  Ping  0 B\n");
        assert_eq!(frame_line(9, false, "Text", 0), "#9  S → C  Text  0 B\n");
    }

    #[test]
    fn manual_http_ws_page_explains_that_the_page_is_not_applicable() {
        assert!(
            empty_page_message(WsRecordKind::Http, crate::Locale::En)
                .contains("open this page manually")
        );
        assert!(
            empty_page_message(WsRecordKind::Http, crate::Locale::ZhCn).contains("手动打开此页")
        );
        assert!(
            empty_page_message(WsRecordKind::WebSocket, crate::Locale::ZhCn)
                .contains("没有已记录的帧")
        );
    }

    #[test]
    fn synthetic_101_with_one_zero_byte_frame_renders_actual_frame_details() {
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.metadata.http_version = "HTTP/1.1".into();
        record.request.method = "GET".into();
        record
            .request
            .headers
            .insert("connection".into(), vec!["Upgrade".into()]);
        record
            .request
            .headers
            .insert("upgrade".into(), vec!["websocket".into()]);
        let response = record.response.as_mut().expect("synthetic HTTP response");
        response.status_code = 101;
        response
            .headers
            .insert("connection".into(), vec!["Upgrade".into()]);
        response
            .headers
            .insert("upgrade".into(), vec!["websocket".into()]);
        let mut frame = proxy::websocket::WsFrame::empty(true);
        frame.opcode = 9;
        frame.opcode_label = "Ping".into();
        record.ws_frame = Some(frame);
        record.ws_frames.clear();

        assert_eq!(kind_for_record(&record), WsRecordKind::WebSocket);
        let page = crate::body::ws_page(&record, 0, crate::Locale::En);
        assert!(page.text.contains("Recorded WebSocket frames: 1"));
        assert!(page.text.contains("#0  C → S  Ping  0 B"));
    }

    #[test]
    fn rejected_upgrade_response_body_remains_readable_after_ws_fallback() {
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.metadata.http_version = "HTTP/1.1".into();
        record.request.method = "GET".into();
        record
            .request
            .headers
            .insert("connection".into(), vec!["Upgrade".into()]);
        record
            .request
            .headers
            .insert("upgrade".into(), vec!["websocket".into()]);
        let response = record.response.as_mut().expect("synthetic HTTP response");
        response.status_code = 400;
        response.headers.clear();
        response.body = Some(proxy::BodyRecord::new_text(
            "HTTP-C-ONLY-93B7".into(),
            false,
        ));
        response.content_length = Some(16);

        let kind = kind_for_record(&record);
        assert_eq!(kind, WsRecordKind::Http);
        assert_eq!(selected_tab_after_detail(5, kind), 2);
        let page =
            crate::inspector::body_view::preview(&record, false, 0, "", "", 0, crate::Locale::En);
        assert!(page.text.contains("HTTP-C-ONLY-93B7"));
    }

    #[test]
    fn ordinary_http_200_unique_response_body_remains_readable_after_ws_fallback() {
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.metadata.http_version = "HTTP/1.1".into();
        record.request.method = "GET".into();
        record.request.headers.clear();
        let response = record.response.as_mut().expect("synthetic HTTP response");
        response.status_code = 200;
        response.headers.clear();
        response.body = Some(proxy::BodyRecord::new_text(
            "HTTP-200-ONLY-4C3A".into(),
            false,
        ));
        response.content_length = Some(18);

        let kind = kind_for_record(&record);
        assert_eq!(kind, WsRecordKind::Http);
        assert_eq!(selected_tab_after_detail(5, kind), 2);
        let page =
            crate::inspector::body_view::preview(&record, false, 0, "", "", 0, crate::Locale::En);
        assert!(page.text.contains("HTTP-200-ONLY-4C3A"));
    }
}
