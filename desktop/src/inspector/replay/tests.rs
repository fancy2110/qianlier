use crate::body;

#[test]
fn curl_omits_known_credentials_and_uses_literal_text() {
    let mut record = proxy::mock::create_mock_traffic_records().remove(0);
    record.request.uri = "http://127.0.0.1/api?q=keep&token=invalid-marker".into();
    record.request.headers.clear();
    for key in [
        "Authorization",
        "Proxy-Authorization",
        "Cookie",
        "Set-Cookie",
        "X-API-Key",
        "X-Auth-Token",
    ] {
        record
            .request
            .headers
            .insert(key.into(), vec!["invalid-marker".into()]);
    }
    record.request.body = Some(proxy::BodyRecord::new_text("@literal text".into(), false));
    let copied = body::curl(&record).unwrap();
    assert!(!copied.contains("invalid-marker"));
    assert!(copied.contains("?q=keep"));
    assert!(copied.contains("--data-raw '@literal text'"));
}

#[test]
fn projection_rejects_bad_targets_and_preserves_binary_and_origin_form() {
    use qianlier::commands::proxy::{ReplayRequestInput, replay_preview};
    let mut record = proxy::mock::create_mock_traffic_records().remove(0);
    for bad in [
        "file:///tmp/invalid",
        "javascript:invalid",
        "http:///invalid",
        "http://127.0.0.1/\n",
        "http://invalid:invalid@127.0.0.1/",
    ] {
        record.request.uri = bad.into();
        assert!(body::curl(&record).is_err());
    }
    record.request.method = "WS".into();
    record.request.uri = "wss://127.0.0.1/demo".into();
    assert!(
        body::curl(&record)
            .unwrap()
            .contains("https://127.0.0.1/demo")
    );
    record.request.uri = "/demo".into();
    record.request.host = Some("127.0.0.1:8100".into());
    record.request.scheme = Some("http".into());
    record.request.query = Some("q=a%20b&access_token=invalid-marker".into());
    record
        .request
        .headers
        .insert("Connection".into(), vec!["custom".into()]);
    record
        .request
        .headers
        .insert("Custom".into(), vec!["skip".into()]);
    record.request.body = Some(proxy::BodyRecord::new_base64(&[0, 255], false));
    let copied = body::curl(&record).unwrap();
    assert!(!copied.contains("--data"));
    let preview = replay_preview(&record, ReplayRequestInput::default(), 2).unwrap();
    assert_eq!(preview.uri, "http://127.0.0.1:8100/demo?q=a%20b");
    assert!(!preview.headers.contains_key("custom"));
    assert_eq!(
        body::bytes(preview.body.as_ref().unwrap()).unwrap(),
        [0, 255]
    );
    record.request.body.as_mut().unwrap().truncated = true;
    assert!(replay_preview(&record, ReplayRequestInput::default(), 2).is_err());
}

#[tokio::test]
async fn invalid_request_never_reaches_listener() {
    use qianlier::{
        Backend,
        commands::proxy::{ReplayBodyInput, ReplayHeaderValue, ReplayRequestInput, replay_request},
        model::traffic::TrafficRecord,
    };
    let owner = Backend::for_ui_tests();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut source = proxy::mock::create_mock_traffic_records().remove(0);
    source.request.uri = format!("http://{}/", listener.local_addr().unwrap());
    let input = ReplayRequestInput {
        source_id: source.id.clone(),
        ..Default::default()
    };
    owner
        .state
        .traffic_store
        .lock()
        .await
        .add_traffic_record(TrafficRecord::Proxy(Box::new(source)));
    for invalid in [
        ReplayRequestInput {
            method: Some("bad method".into()),
            ..input.clone()
        },
        ReplayRequestInput {
            headers: Some(std::collections::HashMap::from([(
                "X-Test".into(),
                ReplayHeaderValue::Single("bad\r\nfield".into()),
            )])),
            ..input.clone()
        },
        ReplayRequestInput {
            body: Some(ReplayBodyInput::Base64 { data: "!".into() }),
            ..input
        },
    ] {
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            replay_request(&owner.state, invalid),
        )
        .await
        .unwrap();
        assert!(result.is_err());
    }
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), listener.accept())
            .await
            .is_err()
    );
    assert_eq!(owner.state.traffic_store.lock().await.len(), 1);
    assert_eq!(owner.gateway.state().as_str(), "idle");
}

#[test]
fn incomplete_upload_never_exports_a_partial_curl() {
    let mut record = proxy::mock::create_mock_traffic_records().remove(0);
    let r = &mut record.request;
    r.method = "POST".into();
    r.uri = "http://127.0.0.1/echo".into();
    r.headers.clear();
    r.content_length = None;
    r.body = None;
    r.headers
        .insert("cOnTeNt-LeNgTh".into(), vec!["16777220".into()]);
    assert!(body::curl(&record).is_err());
    record.request.headers.clear();
    record
        .request
        .headers
        .insert("Transfer-Encoding".into(), vec!["chunked".into()]);
    assert!(body::curl(&record).is_err());
    record.request.body = Some(proxy::BodyRecord::empty());
    assert!(body::curl(&record).is_ok());
    record.request.headers.clear();
    record.request.body = Some(proxy::BodyRecord {
        truncated: true,
        ..proxy::BodyRecord::empty()
    });
    assert!(body::curl(&record).is_err());
    record.request.body = Some(proxy::BodyRecord::new_text("prefix".into(), true));
    assert!(body::curl(&record).is_err());
}

#[test]
fn duplicate_json_header_members_and_arrays_follow_input_order() {
    use super::editor::parse_headers;
    let fields =
        parse_headers(r#"{"x-test":"one","X-Test":["two","three"],"x-test":"four"}"#).unwrap();
    assert_eq!(fields["x-test"], ["one", "two", "three", "four"]);
    for invalid in [r#"{"a":[]}"#, r#"{"a":"x\n"}"#, r#"{"a":"ok"} extra"#] {
        assert!(parse_headers(invalid).is_none());
    }
}

#[test]
fn replay_notices_distinguish_local_rejection_from_unknown_delivery() {
    use super::{ReplayFailure::*, failure_notice};
    for edited in [false, true] {
        let failed = failure_notice(NoResponse, edited);
        assert_eq!(
            failed.guidance[1],
            "未收到响应。服务器可能已处理请求，请核对后再重试。"
        );
        assert!(failed.guidance[0].contains("may have processed"));
        for reason in [NoResponse, IncompleteResponse, Interrupted] {
            let notice = failure_notice(reason, edited);
            assert!(notice.title[0].contains("unknown"));
            assert!(notice.title[1].contains("待核对"));
            assert!(notice.guidance[0].contains("before retrying"));
            assert!(notice.guidance[1].contains("核对"));
        }
        let partial = failure_notice(IncompleteResponse, edited);
        assert_ne!(partial.guidance, failed.guidance);
        assert!(partial.guidance[0].contains("incomplete"));
        for reason in [SourceUnavailable, InvalidRequest, ClientSetup] {
            assert!(failure_notice(reason, edited).guidance[1].contains("未发送"));
        }
        assert!(failure_notice(SourceChanged, edited).guidance[1].contains("已收到响应"));
    }
}
