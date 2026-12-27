use super::*;

fn history_records() -> (proxy::TrafficRecord, proxy::TrafficRecord) {
    let mut old = proxy::mock::create_mock_traffic_records().remove(0);
    old.id = "history-200".into();
    old.metadata.source = proxy::TrafficSource::Proxy;
    old.metadata.connection_id = Some("conn-history".into());
    old.metadata.replay_of = None;
    let size = old
        .response
        .as_ref()
        .and_then(|response| response.body.as_ref())
        .map(|body| body.size as u64)
        .expect("fixture body");
    let response = old.response.as_mut().expect("fixture response");
    response
        .headers
        .insert("etag".into(), vec!["\"v3\"".into()]);
    response.content_length = Some(size);
    let start = 1_700_000_000_000;
    old.timing.start_time = start;
    old.timing.end_time = Some(start + 54);
    old.timing.total_duration_ms = Some(54);

    let new_id = "history-304";
    let mut current = old.clone();
    current.id = new_id.into();
    current
        .request
        .headers
        .insert("if-none-match".into(), vec!["\"v3\"".into()]);
    let response = current.response.as_mut().expect("fixture response");
    response.status_code = 304;
    response.status_text = "Not Modified".into();
    response.headers.clear();
    response
        .headers
        .insert("etag".into(), vec!["\"v3\"".into()]);
    response.body = None;
    response.content_type = None;
    response.content_length = None;
    response.body_omitted = false;
    let start = old.timing.end_time.expect("fixture end") + 1_000;
    current.timing.start_time = start;
    current.timing.end_time = Some(start + 40);
    current.timing.total_duration_ms = Some(40);

    (old, current)
}

#[gpui_kit::test]
fn return_304_icon_restores_304_detail(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let (old, current) = history_records();
    let old_id = old.id.clone();
    let current_id = current.id.clone();
    let store = &app.owner.state.traffic_store;
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(old)));
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(current)));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, current_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == current_id
            && s.ins.record.is_some()
            && s.ins.formatted.previous.as_deref() == Some(old_id.as_str())
    });
    app.click(cx, "previous-response");
    app.wait(cx, |s| {
        s.ins.selected == old_id
            && s.ins.record.is_some()
            && s.ins.back_to_304.as_deref() == Some(current_id.as_str())
            && s.ins.formatted.previous.is_none()
    });

    let label = cx.update(|cx| app.view.read(cx).locale().text("Back to 304", "返回 304"));
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let back = w.find("return-304");
        assert!(back.visible());
        assert_eq!(back.label(), Some(label));
        assert_eq!(back.bounds().size.width, px(32.));
        assert_eq!(back.bounds().size.height, px(32.));
        w.hover("return-304", cx);
    })
    .unwrap();
    app.click(cx, "return-304");
    app.wait(cx, |s| {
        s.ins.selected == current_id && s.ins.record.is_some() && s.ins.back_to_304.is_none()
    });
}

#[gpui_kit::test]
fn return_draft_icon_restores_notes_tab_and_keeps_draft(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let fixture = proxy::mock::create_mock_traffic_records().remove(0);
    let id = fixture.id.clone();
    app.owner
        .state
        .traffic_store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(fixture)));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);
    app.click(cx, id);
    app.wait(cx, |s| s.ins.record.is_some());
    app.choose(cx, "request-more", "备注");
    app.wait(cx, |s| s.ins.tab == 7);
    cx.update_window(app.window, |_, w, cx| {
        app.view
            .read(cx)
            .notes
            .clone()
            .update(cx, |n, cx| n.set_value("draft", w, cx));
    })
    .unwrap();
    app.click(cx, "Response");
    app.wait(cx, |s| s.ins.tab == 2);
    app.view.update(cx, |s, cx| {
        s.ins.selected_ix = None;
        cx.notify();
    });
    cx.update_window(app.window, |_, w, cx| w.render_frame(cx))
        .unwrap();

    let label = cx.update(|cx| {
        app.view
            .read(cx)
            .locale()
            .text("Return to draft", "返回草稿")
    });
    cx.update_window(app.window, |_, w, cx| {
        let back = w.find("return-draft");
        assert!(back.visible());
        assert_eq!(back.label(), Some(label));
        assert_eq!(back.bounds().size.width, px(32.));
        assert_eq!(back.bounds().size.height, px(32.));
        w.hover("return-draft", cx);
    })
    .unwrap();
    app.click(cx, "return-draft");
    app.wait(cx, |s| s.ins.tab == 7 && s.ins.selected_ix == Some(0));
    cx.update(|cx| {
        assert_eq!(app.view.read(cx).notes.read(cx).value().as_ref(), "draft");
    });
}
