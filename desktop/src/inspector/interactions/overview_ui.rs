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
fn returning_from_settings_restores_proxy_selection_and_tab(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    for (key, id) in [
        ("http-json-200", "context-a"),
        ("connect-passthrough", "context-b"),
        ("http-json-200", "context-c"),
    ] {
        add_record(&app, fixture_record(key, id));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 3);
    app.click(cx, "context-b");
    app.wait(cx, |s| {
        s.ins.selected == "context-b" && s.ins.record.is_some()
    });
    app.click(cx, "Timing");
    app.wait(cx, |s| s.ins.tab == 3);
    cx.update_window(app.window, |_, w, cx| {
        w.click("traffic-query", cx);
        w.input("no-synthetic-match", cx);
    })
    .unwrap();
    app.wait(cx, |s| s.ins.rows.is_empty() && s.ins.record.is_some());
    let (list_scroll, detail_scroll) = cx.update(|cx| {
        let s = app.view.read(cx);
        (s.ins.scroll.clone(), s.ins.navigation.scroll.clone())
    });

    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy
            && s.ins.selected == "context-b"
            && s.ins.record.is_some()
            && s.ins.tab == 3
            && s.ins.rows.is_empty()
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.query.read(cx).value(), "no-synthetic-match");
        assert!(std::rc::Rc::ptr_eq(&list_scroll.0, &s.ins.scroll.0));
        assert!(std::rc::Rc::ptr_eq(
            &detail_scroll.0,
            &s.ins.navigation.scroll.0
        ));
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("Proxy").focused(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
fn route_return_keeps_unsaved_note_and_tag_drafts(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let record = fixture_record("http-json-200", "draft-session");
    add_record(&app, record);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);
    app.click(cx, "draft-session");
    app.wait(cx, |s| s.ins.record.is_some());
    cx.update_window(app.window, |_, w, cx| {
        app.view.read(cx).notes.clone().update(cx, |n, cx| {
            n.set_value("unsaved note", w, cx);
        });
        app.view.read(cx).tags.clone().update(cx, |t, cx| {
            t.set_value("unsaved, labels", w, cx);
        });
    })
    .unwrap();

    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy && s.ins.selected == "draft-session" && s.ins.record.is_some()
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.notes.read(cx).value(), "unsaved note");
        assert_eq!(s.tags.read(cx).value(), "unsaved, labels");
    });
    cx.update_window(app.window, |_, w, cx| {
        app.view.read(cx).notes.clone().update(cx, |n, cx| {
            n.set_value("", w, cx);
        });
        app.view.read(cx).tags.clone().update(cx, |t, cx| {
            t.set_value("", w, cx);
        });
    })
    .unwrap();
    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.ins.selected == "draft-session" && s.ins.record.is_some()
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert!(s.notes.read(cx).value().is_empty());
        assert!(s.tags.read(cx).value().is_empty());
    });
}

#[gpui_kit::test]
fn repeated_route_changes_keep_pending_context_and_drafts(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    add_record(&app, fixture_record("http-json-200", "pending-context"));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);
    app.click(cx, "pending-context");
    app.wait(cx, |s| s.ins.record.is_some());
    app.click(cx, "Timing");
    app.wait(cx, |s| s.ins.tab == 3);
    cx.update_window(app.window, |_, w, cx| {
        app.view.read(cx).notes.clone().update(cx, |n, cx| {
            n.set_value("pending note", w, cx);
        });
        app.view.read(cx).tags.clone().update(cx, |t, cx| {
            t.set_value("pending tag", w, cx);
        });
    })
    .unwrap();

    let store_gate = app
        .runtime
        .block_on(app.owner.state.traffic_store.clone().lock_owned());
    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    app.click(cx, "Proxy");
    app.wait(cx, |s| s.route == Route::Proxy && s.ins.selected.is_empty());
    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    app.click(cx, "Proxy");
    app.wait(cx, |s| s.route == Route::Proxy && s.ins.selected.is_empty());
    drop(store_gate);

    app.wait(cx, |s| {
        s.ins.selected == "pending-context" && s.ins.record.is_some() && s.ins.tab == 3
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.notes.read(cx).value(), "pending note");
        assert_eq!(s.tags.read(cx).value(), "pending tag");
    });
}

#[gpui_kit::test]
fn route_return_preserves_long_list_visible_anchor(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    cx.update(|cx| app.view.update(cx, |s, _| s.ins.tree = false));
    for ix in 0..32 {
        let id = format!("long-list-{ix:02}");
        let mut record = fixture_record("http-json-200", &id);
        let TrafficRecord::Proxy(inner) = &mut record else {
            unreachable!()
        };
        inner.request.host = Some(format!("host-{ix:02}.example.test"));
        inner.request.path = format!("/{ix:02}");
        inner.request.uri = format!("http://host-{ix:02}.example.test/{ix:02}");
        if ix == 15 {
            let response = inner.response.as_mut().expect("fixture response");
            response.content_type = Some("text/plain".into());
            response.body = Some(proxy::BodyRecord::new_text(
                (0..80)
                    .map(|line| format!("line-{line:02}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
                false,
            ));
        }
        add_record(&app, record);
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 32 && !s.ins.tree);
    app.click(cx, "long-list-15");
    app.wait(cx, |s| {
        s.ins.selected == "long-list-15" && s.ins.record.is_some()
    });
    app.click(cx, "Response");
    app.wait(cx, |s| s.ins.tab == 2 && s.ins.lines.len() > 60);
    cx.update(|cx| {
        app.view.update(cx, |s, _| {
            s.ins
                .scroll
                .scroll_to_item(15, gpui_kit::ScrollStrategy::Top);
            s.ins
                .navigation
                .scroll
                .scroll_to_item(50, gpui_kit::ScrollStrategy::Top);
        });
    });
    let visible_before = cx
        .update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            ["long-list-14", "long-list-15", "long-list-16"].map(|id| w.find(id).visible())
        })
        .unwrap();
    let detail_offset_before = cx.update(|cx| {
        app.view
            .read(cx)
            .ins
            .navigation
            .scroll
            .0
            .borrow()
            .base_handle
            .offset()
    });

    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.ins.selected == "long-list-15" && s.ins.record.is_some() && s.ins.tab == 2
    });
    let detail_offset_after = cx.update(|cx| {
        app.view
            .read(cx)
            .ins
            .navigation
            .scroll
            .0
            .borrow()
            .base_handle
            .offset()
    });
    assert_eq!(detail_offset_after, detail_offset_before);
    let visible_after = cx
        .update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            ["long-list-14", "long-list-15", "long-list-16"].map(|id| w.find(id).visible())
        })
        .unwrap();
    assert_eq!(visible_after, visible_before);
}

#[gpui_kit::test]
fn missing_replay_original_keeps_child_selected(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let mut child = fixture_record("connect-passthrough", "replay-child");
    let TrafficRecord::Proxy(inner) = &mut child else {
        unreachable!()
    };
    inner.metadata.replay_of = Some("expired-original".into());
    add_record(&app, child);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);
    app.click(cx, "replay-child");
    app.wait(cx, |s| s.ins.record.is_some());
    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    app.click(cx, "overview-replay-tags-replay_of");
    app.wait(cx, |s| {
        s.ins.selected == "replay-child" && s.ins.record.is_some()
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(
            s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .map(|r| r.id.as_str()),
            Some("replay-child")
        );
        assert_eq!(s.ins.tab, 0);
        assert!(
            s.notifications.entry_len() > 0,
            "expired original must report a recoverable error"
        );
    });
}

#[gpui_kit::test]
fn replay_original_entry_opens_live_source(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    cx.update(|cx| app.view.update(cx, |s, _| s.ins.tree = false));
    add_record(&app, fixture_record("http-json-200", "live-original"));
    let mut child = fixture_record("http-json-200", "replay-child");
    let TrafficRecord::Proxy(inner) = &mut child else {
        unreachable!()
    };
    inner.request.host = Some("child.example.test".into());
    inner.request.path = "/child".into();
    inner.request.uri = "http://child.example.test/child".into();
    inner.metadata.replay_of = Some("live-original".into());
    add_record(&app, child);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, "replay-child");
    app.wait(cx, |s| s.ins.record.is_some());
    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    app.click(cx, "overview-replay-tags-replay_of");
    app.wait(cx, |s| {
        s.ins.selected == "live-original" && s.ins.record.is_some()
    });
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
