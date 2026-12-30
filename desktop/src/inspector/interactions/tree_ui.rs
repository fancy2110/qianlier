// Tree buckets, folding and selection through the native Workspace harness.
use super::*;

fn failed_connect(id: &str, start: u64) -> TrafficRecord {
    let mut record = proxy::mock::create_mock_traffic_records().remove(0);
    record.id = id.into();
    record.request.method = "CONNECT".into();
    record.request.uri = "https://example.test:443".into();
    record.request.host = Some("example.test".into());
    record.request.path = String::new();
    record.metadata.tls_enabled = true;
    record.metadata.inspection_mode = None;
    record.metadata.source = proxy::TrafficSource::Proxy;
    // The terminal 525 record is inserted directly (not as a live relay
    // update), so leave connection_id unset; the native timing failure is the
    // trusted stage evidence used by the shared status table.
    record.metadata.connection_id = None;
    record.metadata.device_id = None;
    record.metadata.device_name = None;
    record.metadata.source_app = None;
    record.metadata.tags.clear();
    record.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
        failure: Some(proxy::timing::Failure::ClientTls),
        ..Default::default()
    }));
    record.timing.start_time = start;
    if let Some(response) = record.response.as_mut() {
        response.status_code = 525;
        response.headers.clear();
    }
    TrafficRecord::Proxy(Box::new(record))
}

fn dial_failed_connect(id: &str, start: u64) -> TrafficRecord {
    let TrafficRecord::Proxy(mut record) = failed_connect(id, start) else {
        unreachable!("the synthetic helper constructs proxy rows")
    };
    record.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
        failure: Some(proxy::timing::Failure::Dial),
        ..Default::default()
    }));
    if let Some(response) = record.response.as_mut() {
        response.status_code = 200;
    }
    TrafficRecord::Proxy(record)
}

#[gpui_kit::test]
fn tree_bucket_keyboard_fold_and_group_headers_keep_the_selected_session(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 880., 540.);
    let store = &app.owner.state.traffic_store;
    store
        .blocking_lock()
        .add_traffic_record(failed_connect("connect-new", 200));
    store
        .blocking_lock()
        .add_traffic_record(failed_connect("connect-old", 100));
    assert_eq!(store.blocking_lock().len(), 2);
    assert_eq!(store.blocking_lock().list_records().len(), 2);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.dispatch(cx, DesktopCommand::ToggleTree);
    app.wait(cx, |s| {
        s.ins.tree && s.ins.rows.len() == 2 && s.ins.rows[1].record_type == "Group"
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let width = w.find("traffic-list").bounds().size.width;
        assert!(width <= px(320.), "narrow list pane is {width:?}");
    })
    .unwrap();
    let bucket = cx.update(|cx| app.view.read(cx).ins.rows[1].id.clone());
    app.click(cx, bucket.clone());
    app.wait(cx, |s| {
        s.ins.rows.len() == 4
            && s.ins
                .rows
                .iter()
                .filter(|row| row.is_entity())
                .map(|row| row.id.clone())
                .collect::<Vec<_>>()
                == vec!["connect-new", "connect-old"]
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.find(bucket.clone()).label().is_some_and(|label| {
                label.contains("隧道组")
                    && label.contains("2 条会话")
                    && label.contains("525")
                    && !label.contains("client-tls")
            }),
            "the group exposes its common native code in its accessible name"
        );
    })
    .unwrap();
    app.click(cx, "connect-new");
    app.wait(cx, |s| {
        s.ins.selected == "connect-new" && s.ins.record.is_some()
    });
    assert_eq!(
        cx.update(|cx| app.view.read(cx).ins.selected_ix),
        Some(2),
        "bucket group is at depth 1 and the member is the first leaf"
    );

    // Left folds the bucket while keeping the selected detail; Right expands
    // the same real leaf again.
    cx.update_window(app.window, |_, w, cx| w.press("left", cx))
        .unwrap();
    app.wait(cx, |s| {
        s.ins.rows.len() == 2
            && s.ins.selected == "connect-new"
            && s.ins.selected_ix.is_none()
            && s.ins.record.is_some()
    });
    cx.update_window(app.window, |_, w, cx| w.press("right", cx))
        .unwrap();
    app.wait(cx, |s| {
        s.ins.rows.len() == 4
            && s.ins.selected == "connect-new"
            && s.ins.selected_ix == Some(2)
            && s.ins.record.is_some()
    });

    // Clicking a group header only folds; it never replaces the selected ID.
    app.click(cx, "group-example.test");
    app.wait(cx, |s| {
        s.ins.rows.len() == 1 && s.ins.selected == "connect-new" && s.ins.record.is_some()
    });
    app.click(cx, "group-example.test");
    app.wait(cx, |s| {
        s.ins.rows.len() == 4 && s.ins.selected == "connect-new" && s.ins.selected_ix == Some(2)
    });

    // Expanding and folding never mutate stored records.
    let stored = store.blocking_lock();
    assert_eq!(stored.len(), 2);
    for id in ["connect-new", "connect-old"] {
        let record = stored.get_by_id(id).expect("stored record");
        let proxy = record.as_proxy().expect("proxy record");
        assert_eq!(proxy.request.method, "CONNECT");
        assert_eq!(proxy.request.uri, "https://example.test:443");
        assert_eq!(proxy.response.as_ref().map(|r| r.status_code), Some(525));
    }
}

#[gpui_kit::test]
fn focusing_search_does_not_change_the_selected_session_or_details(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 880., 540.);
    let store = &app.owner.state.traffic_store;
    store
        .blocking_lock()
        .add_traffic_record(failed_connect("focus-target", 100));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);

    app.click(cx, "focus-target");
    app.wait(cx, |s| {
        s.ins.selected == "focus-target" && s.ins.record.is_some()
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let row_before = w.find("focus-target").bounds();
        assert_eq!(w.find("traffic-list").focused(), Some(true));
        w.click("traffic-query", cx);
        assert_eq!(w.find("traffic-query").focused(), Some(true));
        assert_eq!(w.find("traffic-list").focused(), Some(false));
        assert_eq!(w.find("focus-target").bounds(), row_before);
    })
    .unwrap();
    assert_eq!(
        cx.update(|cx| app.view.read(cx).ins.selected.clone()),
        "focus-target",
        "moving focus to search preserves the selected entity"
    );
    assert!(cx.update(|cx| app.view.read(cx).ins.record.is_some()));
}

#[gpui_kit::test]
fn folded_dial_failure_keeps_200_and_shows_localized_failure_text(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 880., 540.);
    let store = &app.owner.state.traffic_store;
    for (id, start) in [("dial-new", 200), ("dial-old", 100)] {
        store
            .blocking_lock()
            .add_traffic_record(dial_failed_connect(id, start));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.dispatch(cx, DesktopCommand::ToggleTree);
    app.wait(cx, |s| {
        s.ins.tree && s.ins.rows.len() == 2 && s.ins.rows[1].record_type == "Group"
    });
    let bucket = cx.update(|cx| app.view.read(cx).ins.rows[1].id.clone());
    let label_id = format!("tunnel-failure-label-{bucket}");

    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let row_bounds = w.find(bucket.clone()).bounds();
        assert!(
            w.find(bucket.clone())
                .label()
                .is_some_and(|label| label.contains("200") && label.contains("上游 TCP")),
            "the group's actual common CONNECT response code remains 200"
        );
        assert!(w.find(label_id.clone()).visible());
        let label_bounds = w.find(label_id.clone()).bounds();
        assert!(label_bounds.size.width > px(0.));
        assert!(
            label_bounds.right() <= row_bounds.right(),
            "localized failure cue fits within the compact row: {label_bounds:?} / {row_bounds:?}"
        );
        assert!(
            row_bounds.size.width <= px(320.),
            "narrow row {row_bounds:?}"
        );
    })
    .unwrap();

    app.click(cx, "locale");
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let row = w.find(bucket.clone());
        assert!(row.label().is_some_and(|label| {
            label.contains("200") && label.contains("upstream TCP connection failed")
        }));
        assert!(w.find(label_id).visible());
        let row_bounds = row.bounds();
        assert!(row_bounds.size.width <= px(320.));
    })
    .unwrap();
}

#[gpui_kit::test]
fn folded_client_tls_failure_shows_only_structured_local_stage_at_narrow_widths(
    cx: &mut TestAppContext,
) {
    for (pane_width, window_width) in [(304., 348.), (356., 400.)] {
        let app = Harness::sized(cx, window_width, 540.);
        let store = &app.owner.state.traffic_store;
        for index in 0..41 {
            store
                .blocking_lock()
                .add_traffic_record(failed_connect(&format!("tls-{index}"), index));
        }
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 41);
        app.dispatch(cx, DesktopCommand::ToggleTree);
        app.wait(cx, |s| {
            s.ins.tree && s.ins.rows.len() == 2 && s.ins.rows[1].record_type == "Group"
        });
        let bucket = cx.update(|cx| app.view.read(cx).ins.rows[1].id.clone());
        let label_id = format!("tunnel-failure-label-{bucket}");

        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let row = w.find(bucket.clone());
            let label = w.find(label_id.clone());
            let code = w.find(format!("tunnel-status-code-{bucket}"));
            let count = w.find(format!("tunnel-session-count-{bucket}"));
            let actual_window_width = w.bounds().size.width;
            let pane_bounds = w.find("traffic-list").bounds();
            let actual_pane_width = pane_bounds.size.width;
            eprintln!(
                "TLS fold measurement: window={actual_window_width:?}, traffic-list pane={actual_pane_width:?}"
            );
            assert_eq!(actual_pane_width, px(pane_width));
            assert_eq!(
                row.label().map(|s| s.contains("525")),
                Some(true)
            );
            assert_eq!(
                row.label().map(|s| s.contains("41 条会话")),
                Some(true)
            );
            assert!(label.visible());
            assert!(
                row.label()
                    .is_some_and(|name| name.contains("客户端 TLS 握手失败"))
            );
            assert!(label.bounds().right() <= row.bounds().right());
            assert!(code.bounds().right() <= pane_bounds.right());
            assert!(label.bounds().left() >= code.bounds().right());
            assert!(count.bounds().left() >= label.bounds().right());
            assert!(count.bounds().right() <= pane_bounds.right());
            assert!(row.bounds().size.width <= actual_pane_width);
            assert!(row.bounds().right() <= pane_bounds.right());
        })
        .unwrap();

        app.click(cx, "locale");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let label = w.find(label_id);
            assert!(label.visible());
            assert!(w.find(bucket.clone()).label().is_some_and(|name| {
                name.contains("client TLS handshake failed at the local proxy")
                    && name.contains("41 sessions")
                    && name.contains("525")
            }));
        })
        .unwrap();
    }
}
