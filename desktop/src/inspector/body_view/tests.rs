use super::{Inspector, Locale, body, graphql, image_preview, preview, size_label};
use proxy::{BodyContent, BodyRecord, TrafficRecord};

fn fixture() -> TrafficRecord {
    proxy::mock::create_mock_traffic_records()
        .into_iter()
        .find(|r| r.response.is_some())
        .unwrap()
}

fn png(width: u32) -> Vec<u8> {
    let rgba = image::RgbaImage::from_pixel(width, 1, image::Rgba([255, 16, 7, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    rgba.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn pretty_decodes_only_local_bounded_raster_bytes() {
    let mut r = fixture();
    let response = r.response.as_mut().unwrap();
    response.content_type = Some("image/png; charset=binary".into());
    response.body = Some(BodyRecord::new_base64(&png(1), false));
    let page = preview(&r, false, 0, "", "", 0, Locale::En);
    assert_eq!(page.image.unwrap().as_bytes(0).unwrap(), [7, 16, 255, 255]);
    assert!(image_preview(&png(4097), "image/png").is_none());
    assert!(image_preview(&png(1), "image/jpeg").is_none());
    assert!(
        image_preview(
            b"<svg><image href='https://example.invalid'/></svg>",
            "image/svg+xml"
        )
        .is_none()
    );
    assert!(image_preview(b"corrupt", "image/png").is_none());
    r.response
        .as_mut()
        .unwrap()
        .body
        .as_mut()
        .unwrap()
        .truncated = true;
    let partial = preview(&r, false, 0, "", "", 0, Locale::ZhCn);
    assert!(partial.image.is_none() && partial.error.is_some());
    let hex = preview(&r, false, 2, "", "", 0, Locale::En);
    assert!(hex.text.contains("89 50 4e 47"));
}

#[test]
fn empty_omitted_partial_and_legacy_lengths_are_distinct() {
    let mut r = fixture();
    let source = vec![0xff; body::LIMIT + 7];
    r.request.body = Some(BodyRecord::from_bytes(&source, body::LIMIT, None));
    let page = preview(&r, true, 3, "", "", 0, Locale::En);
    assert!(page.error.is_some());
    assert!(
        page.caption
            .as_deref()
            .unwrap()
            .contains("Captured 2097152 B · Original 2097159 B · Truncated")
    );
    assert!(
        size_label(&BodyRecord::new_text("文".into(), true), 3, Locale::En)
            .contains("Original unknown")
    );
    r.request.body = Some(BodyRecord::empty());
    assert!(
        preview(&r, true, 0, "", "", 0, Locale::En)
            .notice
            .is_some_and(|(_, reason)| reason == "Empty body")
    );
    r.request.body = Some(BodyRecord {
        truncated: true,
        ..BodyRecord::empty()
    });
    r.request.content_length = None;
    let missing = preview(&r, true, 0, "", "", 0, Locale::En);
    assert!(
        missing.notice.unwrap().1.contains("not retained")
            && missing.caption.unwrap().contains("Original unknown")
    );
    let response = r.response.as_mut().unwrap();
    response.status_code = 204;
    response.content_length = None;
    response.body = None;
    assert!(
        preview(&r, false, 0, "", "", 0, Locale::En)
            .caption
            .unwrap()
            .contains("Empty body")
    );
    assert!(graphql::render(&r, Locale::En).ends_with("Empty response"));
    r.request.body = Some(BodyRecord::new_binary(vec![0xff, 0xfe], false));
    assert!(
        preview(&r, true, 0, "", "", 0, Locale::En)
            .error
            .unwrap()
            .contains("Binary body")
    );
    r.response = None;
    assert_eq!(
        preview(&r, false, 0, "", "", 0, Locale::En)
            .notice
            .unwrap()
            .0,
        "No response"
    );
}

#[test]
fn graphql_post_get_variables_and_data_errors_share_one_session() {
    let mut r = fixture();
    r.request.method = "POST".into();
    r.request.body=Some(BodyRecord::new_text(serde_json::json!({
        "operationName":"Save","query":"mutation Save($id:ID!){save(id:$id)}","variables":{"id":"a/b~文"}
    }).to_string(),false));
    r.response.as_mut().unwrap().body = Some(BodyRecord::new_text(
        r#"{"data":null,"errors":[{"message":"invalid"}]}"#.into(),
        false,
    ));
    let post = graphql::render(&r, Locale::En);
    for expected in [
        "MUTATION Save",
        "mutation Save($id:ID!)",
        "variables",
        "a/b~文",
        "data\nnull",
        "errors\n[",
        "invalid",
    ] {
        assert!(post.contains(expected), "{expected}");
    }
    r.request.method = "GET".into();
    r.request.query =
        Some("query=query+Read%7Buser%7D&variables=%7B%22id%22%3A%22%E6%96%87%2B%22%7D".into());
    let get = graphql::render(&r, Locale::En);
    assert!(
        get.contains("QUERY Read")
            && get.contains("query Read{user}")
            && get.contains("文+")
            && !get.contains("Save")
    );
    r.response.as_mut().unwrap().body = Some(BodyRecord::empty());
    assert!(graphql::render(&r, Locale::En).ends_with("Empty response"));
    for malformed in [
        BodyContent::Base64("!!!".into()),
        BodyContent::Text("{bad".into()),
    ] {
        r.response.as_mut().unwrap().body = Some(BodyRecord {
            size: 4,
            content: malformed,
            ..BodyRecord::empty()
        });
        assert!(graphql::render(&r, Locale::En).contains("Cannot parse response"));
    }
    r.response = None;
    assert!(graphql::render(&r, Locale::En).ends_with("No response"));
}

#[test]
fn late_body_cannot_repopulate_reselected_or_cleared_detail() {
    let mut state = Inspector::default();
    let old = state.begin_detail("A".into());
    let middle = state.begin_detail("B".into());
    let current = state.begin_detail("A".into());
    for stale in [old, middle] {
        state.install_body(
            stale,
            body::Page {
                image: image_preview(&png(1), "image/png"),
                ..Default::default()
            },
            vec!["old".into()],
            0,
        );
    }
    assert!(state.lines.is_empty() && state.formatted.image.is_none());
    state.install_body(current, body::Page::default(), vec!["new".into()], 0);
    assert_eq!(state.lines[0].as_ref(), "new");
    state.reset();
    state.install_body(current, body::Page::default(), vec!["old".into()], 0);
    assert!(state.lines.is_empty());
}

#[test]
fn body_page_keeps_offsets_and_copy_free_of_metadata() {
    let mut r = fixture();
    let text = r#"{"count":14}"#;
    let response = r.response.as_mut().unwrap();
    response.status_code = 200;
    response.headers.clear();
    response.content_type = Some("application/json".into());
    response.body = Some(BodyRecord::new_text(text.into(), false));
    let pretty = preview(&r, false, 0, "", "", 0, Locale::ZhCn);
    assert_eq!(pretty.text.lines().next(), Some("{"));
    let raw = preview(&r, false, 1, "", "", 0, Locale::En);
    assert_eq!(raw.text, text);
    assert!(raw.caption.unwrap().contains("12 B · application/json"));
    assert!(
        preview(&r, false, 2, "", "", 0, Locale::En)
            .text
            .starts_with("00000000")
    );
    assert_eq!(
        super::content::clipboard(
            &crate::TrafficRecord::Proxy(Box::new(r.clone())),
            false,
            1,
            Locale::En
        )
        .unwrap(),
        text
    );
    for status in [204, 304] {
        r.response.as_mut().unwrap().status_code = status;
        let page = preview(&r, false, 0, "", "", 0, Locale::En);
        assert!(page.text.is_empty() && page.notice.is_some());
    }
}
