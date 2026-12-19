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
