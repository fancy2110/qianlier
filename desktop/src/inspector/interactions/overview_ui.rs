use super::*;
use gpui_kit::component::WindowExt as _;

fn fixture_record(key: &str, id: &str) -> TrafficRecord {
    let scenario = proxy::fixtures::scenario(key).expect("scenario");
    let mut record = proxy::mock::scenario_to_record(&scenario, 0);
    record.id = id.into();
    TrafficRecord::Proxy(Box::new(record))
}

fn add_record(app: &Harness, record: TrafficRecord) {
    app.owner
        .state
        .traffic_store
        .blocking_lock()
        .add_traffic_record(record);
}

#[gpui_kit::test]
fn overview_renders_structured_sections_and_raw_json_collapsed(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let mut record = fixture_record("tunnel-http-200", "overview-one");
    let TrafficRecord::Proxy(inner) = &mut record else {
        unreachable!()
    };
    inner.metadata.notes = Some("review this".into());
    inner.metadata.connection_id = Some("connection-0123456789abcdef-tail".into());
    add_record(&app, record);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);
    app.click(cx, "overview-one");
    app.wait(cx, |s| {
        s.ins.selected == "overview-one" && s.ins.record.is_some()
    });
    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert!(s.ins.lines.is_empty());
        assert!(s.ins.formatted.text.is_empty());
        assert!(!s.ins.overview_raw_open);
        let overview = s.ins.overview.as_ref().unwrap();
        assert_eq!(
            overview
                .sections
                .iter()
                .map(|section| section.id)
                .collect::<Vec<_>>(),
            ["summary", "connection", "device", "tags"]
        );
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("overview-scroll").visible());
        for id in [
            "overview-section-summary",
            "overview-section-connection",
            "overview-section-device",
            "overview-section-tags",
            "overview-field-summary-status",
            "overview-field-connection-connection_id",
            "overview-copy-connection-connection_id",
            "overview-edit-tags-tags",
            "overview-edit-tags-notes",
        ] {
            assert!(w.find(id).visible(), "{id} missing");
        }
        let toggle = w.find("overview-raw-toggle");
        assert!(toggle.visible());
        assert_eq!(toggle.expanded(), Some(false));
        assert!(w.try_find("overview-raw-json").is_none());
    })
    .unwrap();
    app.click(cx, "overview-raw-toggle");
    app.wait(cx, |s| s.ins.overview_raw_open);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("overview-raw-json").visible());
        assert_eq!(w.find("overview-raw-toggle").expanded(), Some(true));
    })
    .unwrap();

    app.click(cx, "locale");
    app.wait(cx, |s| !s.chinese);
    cx.update(|cx| {
        let s = app.view.read(cx);
        let overview = s.ins.overview.as_ref().unwrap();
        assert_eq!(overview.sections[0].title, "Summary");
        assert!(
            overview
                .sections
                .iter()
                .any(|section| section.title == "Device & app")
        );
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("overview-section-device").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
fn overview_alert_ssl_facts_and_jumps(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    add_record(&app, fixture_record("http-json-200", "original"));
    let mut failed = fixture_record("connect-passthrough", "failed");
    let TrafficRecord::Proxy(inner) = &mut failed else {
        unreachable!()
    };
    inner.metadata.replay_of = Some("original".into());
    inner.metadata.notes = Some("check this".into());
    inner.metadata.connection_id = Some("conn-failed".into());
    inner.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
        failure: Some(proxy::timing::Failure::ClientTls),
        ..Default::default()
    }));
    let headers = &mut inner.response.as_mut().expect("response").headers;
    headers.insert("X-Qianlier-Failure-Stage".into(), vec!["client-tls".into()]);
    headers.insert("X-Qianlier-Tls-Reason".into(), vec!["UnknownCA".into()]);
    headers.insert("X-Qianlier-Tls-Error".into(), vec!["alert received".into()]);
    headers.insert("X-Qianlier-Alpn".into(), vec!["h2".into()]);
    headers.insert(
        "X-Qianlier-Tunnel".into(),
        vec!["TLS handshake failed; content not decrypted".into()],
    );
    add_record(&app, failed);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, "failed");
    app.wait(cx, |s| s.ins.selected == "failed" && s.ins.record.is_some());
    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    cx.update(|cx| {
        let overview = app.view.read(cx).ins.overview.as_ref().unwrap();
        assert!(overview.alert.is_some());
        assert!(overview.alert.as_ref().unwrap().title.contains("TLS"));
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        for id in [
            "overview-alert-block",
            "overview-view-failure-details",
            "overview-jump-summary-duration",
            "overview-replay-tags-replay_of",
        ] {
            assert!(w.find(id).visible(), "{id} missing");
        }
    })
    .unwrap();

    app.click(cx, "overview-view-failure-details");
    app.wait(cx, |s| s.ins.tab == 8);
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert!(s.ins.lines.is_empty());
        assert!(s.ins.formatted.text.is_empty());
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        for id in [
            "ssl-scroll",
            "ssl-section-tls",
            "ssl-section-diagnostics",
            "ssl-field-tls-tls_version",
            "ssl-field-diagnostics-tls_error",
            "ssl-copy-diagnostics-tls_error",
            "ssl-details-diagnostics-tls_error",
        ] {
            assert!(w.find(id).visible(), "{id} missing");
        }
    })
    .unwrap();
    app.click(cx, "ssl-details-diagnostics-tls_error");
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.has_active_dialog(cx));
        w.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();

    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    app.click(cx, "overview-jump-summary-duration");
    app.wait(cx, |s| s.ins.tab == 3);

    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    app.click(cx, "overview-edit-tags-tags");
    app.wait(cx, |s| s.ins.tab == 6);

    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    app.click(cx, "overview-edit-tags-notes");
    app.wait(cx, |s| s.ins.tab == 7);

    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    app.click(cx, "overview-replay-tags-replay_of");
    app.wait(cx, |s| {
        s.ins.selected == "original" && s.ins.record.is_some()
    });

    let mut dial = fixture_record("connect-passthrough", "dial-failed");
    let TrafficRecord::Proxy(inner) = &mut dial else {
        unreachable!()
    };
    inner.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
        failure: Some(proxy::timing::Failure::Dial),
        ..Default::default()
    }));
    add_record(&app, dial);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == "dial-failed"));
    app.click(cx, "dial-failed");
    app.wait(cx, |s| {
        s.ins.selected == "dial-failed" && s.ins.record.is_some()
    });
    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let action = w.find("overview-view-failure-details");
        assert!(action.visible());
        assert!(action.label().unwrap().contains("耗时"));
    })
    .unwrap();
    app.click(cx, "overview-view-failure-details");
    app.wait(cx, |s| s.ins.tab == 3);
}

#[gpui_kit::test]
fn overview_narrow_stays_within_viewport(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 480., 320.);
    add_record(&app, fixture_record("tunnel-http-200", "narrow-overview"));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);
    app.click(cx, "narrow-overview");
    app.wait(cx, |s| s.ins.record.is_some());
    app.click(cx, "toggle-details");
    app.wait(cx, |s| s.ins.show_details);
    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let scroll = w.find("overview-scroll");
        assert!(scroll.visible() && scroll.bounds().right() <= px(480.));
        let summary = w.find("overview-section-summary");
        assert!(summary.visible() && summary.bounds().right() <= px(480.));
        for id in [
            "overview-section-device",
            "overview-section-tags",
            "overview-raw-toggle",
        ] {
            let item = w.find(id);
            assert!(
                item.bounds().right() <= px(480.),
                "{id} overflows horizontally: {:?}",
                item.bounds()
            );
        }
    })
    .unwrap();
}
