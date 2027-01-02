use super::*;
use crate::notifications::{Fault, Issue};
use gpui_kit::test::TestQueryExt;

#[gpui_kit::test]
fn slow_request_lookup_edit_return_and_clear(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 880., 540.);
    let mut fixture = proxy::mock::create_mock_traffic_records().remove(0);
    fixture.request.method = "GET".into();
    fixture.request.uri = "http://localhost/metrics?token=private".into();
    fixture.request.host = Some("localhost".into());
    fixture.request.path = "/metrics?token=private".into();
    fixture.timing.total_duration_ms = Some(30);
    app.owner
        .state
        .traffic_store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(fixture)));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);
    app.click(cx, "network-stats");
    app.wait(cx, |s| s.ins.tools.report.is_some());
    app.click(cx, "slow-0-GET localhost:80 /metrics");
    app.wait(cx, |s| s.ins.tab == 3 && s.ins.record.is_some());
    app.click(cx, "dns-current");
    // Change the name before the current-thread runtime can complete localhost.
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.click("dns-host", cx);
        w.press("secondary-a", cx);
        w.input("bad url", cx);
        w.press("enter", cx);
    })
    .unwrap();
    app.wait(cx, |s| s.ins.tools.invalid_lookup());
    cx.update(|cx| assert_eq!(app.view.read(cx).notifications.event_count(), 0));
    app.dispatch(cx, DesktopCommand::ReplaySelected);
    cx.update(|cx| assert!(!app.view.read(cx).replaying()));
    app.click(cx, "network-stats");
    app.wait(cx, |s| s.ins.tools.report.is_some());
    app.owner
        .state
        .traffic_store
        .blocking_lock()
        .clear()
        .expect("clear test store");
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.total == 0 && s.ins.record.is_none());
}

#[gpui_kit::test]
fn load_error_is_published_once_and_leaving_aborts_open_request(cx: &mut TestAppContext) {
    use tokio::{io::AsyncReadExt, time::timeout};
    let app = Harness::sized(cx, 880., 540.);
    let listener = app
        .runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let target = format!("http://{}/read", listener.local_addr().unwrap());
    let edit = |cx: &mut TestAppContext, text: &str| {
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            w.click("load-url", cx);
            w.press("secondary-a", cx);
            w.input(text, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    app.click(cx, "network-load");
    edit(cx, "invalid");
    app.click(cx, "load-review");
    cx.update(|cx| assert_eq!(app.view.read(cx).notifications.event_count(), 1));
    edit(cx, &target);
    for button in ["load-review", "load-authorized", "load-start"] {
        app.click(cx, button);
    }
    let mut socket = app.runtime.block_on(async {
        timeout(Duration::from_secs(2), async {
            let (mut stream, peer) = listener.accept().await.unwrap();
            assert!(peer.ip().is_loopback());
            let mut buf = vec![];
            while !buf.ends_with(b"\r\n\r\n") {
                buf.push(stream.read_u8().await.unwrap());
            }
            assert!(buf.starts_with(b"GET /read "));
            stream
        })
        .await
        .unwrap()
    });
    app.click(cx, "network-stats");
    app.runtime.block_on(async {
        let mut byte = [0; 1];
        assert_eq!(
            timeout(Duration::from_secs(1), socket.read(&mut byte))
                .await
                .unwrap()
                .unwrap(),
            0
        );
    });
    app.wait(cx, |s| s.ins.tools.report.is_some());
    cx.update(|cx| assert_eq!(app.view.read(cx).notifications.event_count(), 1));
}

#[gpui_kit::test]
fn confirmed_clear_rejects_inflight_lookup_and_hidden_preview(cx: &mut TestAppContext) {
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
    cx.update_window(app.window, |_, w, cx| {
        app.view.update(cx, |s, cx| s.select_detail(id, w, cx));
    })
    .unwrap();
    app.wait(cx, |s| s.ins.record.is_some());
    app.click(cx, "network-dns");
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.click("dns-host", cx);
        w.input("invalid domain", cx);
        w.press("enter", cx);
        app.view.update(cx, |s, cx| {
            let request = s.ins.request;
            s.format(w, cx);
            assert_eq!(request, s.ins.request);
            s.clear_sessions(w, cx);
            s.finish_clear(true, w, cx);
            assert!(s.ins.clearing);
        });
    })
    .unwrap();
    app.wait(cx, |s| {
        !s.ins.clearing && s.ins.total == 0 && s.ins.rows.is_empty()
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert!(!s.in_network_tool() && !s.ins.tools.invalid_lookup());
        assert!(s.ins.record.is_none() && s.ins.tools.report.is_none());
        assert_eq!(s.notifications.event_count(), 0);
    });
}

#[gpui_kit::test]
fn sidebar_tools_open_panels_toggle_and_leave_title_bar_clean(cx: &mut TestAppContext) {
    use crate::inspector::NetworkTool;
    let app = Harness::sized(cx, 1220., 790.);
    let labels = cx.update(|cx| {
        let locale = app.view.read(cx).locale();
        NetworkTool::ALL.map(|tool| {
            let (en, zh) = tool.label();
            locale.text(en, zh).to_string()
        })
    });
    let check = |cx: &mut TestAppContext, tool: NetworkTool, active: bool| {
        let expected = &labels[NetworkTool::ALL.iter().position(|t| *t == tool).unwrap()];
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let all = w.find_all(tool.id());
            assert_eq!(all.len(), 1, "{tool:?} must be registered once");
            let snap = &all[0];
            let bounds = snap.bounds();
            assert!(snap.visible(), "{tool:?} hidden");
            assert!(
                bounds.right() <= px(54.) && bounds.top() >= px(44.),
                "{tool:?} not in rail: {bounds:?}"
            );
            assert_eq!(snap.label(), Some(expected.as_str()));
            assert_eq!(snap.checked(), Some(active), "{tool:?}");
            for hit in w.find_all_by_label(expected) {
                let title_bar = hit.bounds().top() < px(44.) && hit.bounds().left() >= px(54.);
                assert!(
                    !title_bar,
                    "{expected} leaked into the title bar: {:?}",
                    hit.bounds()
                );
            }
        })
        .unwrap();
    };
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("Proxy").checked(), Some(true));
    })
    .unwrap();
    for tool in NetworkTool::ALL {
        check(cx, tool, false);
    }
    for tool in NetworkTool::ALL {
        app.click(cx, tool.id());
        app.wait(cx, |s| s.network_tool_active(tool));
        check(cx, tool, true);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("Proxy").checked(), Some(false));
        })
        .unwrap();
        // Clicking the active tool returns to the session list.
        app.click(cx, tool.id());
        app.wait(cx, |s| s.route == Route::Proxy && !s.in_network_tool());
        check(cx, tool, false);
    }
    // Switching between active tools and returning through the Proxy entry.
    app.click(cx, "network-stats");
    app.wait(cx, |s| s.network_tool_active(NetworkTool::Stats));
    app.click(cx, "network-dns");
    app.wait(cx, |s| s.network_tool_active(NetworkTool::Dns));
    check(cx, NetworkTool::Stats, false);
    check(cx, NetworkTool::Dns, true);
    app.click(cx, "Proxy");
    app.wait(cx, |s| s.route == Route::Proxy && !s.in_network_tool());
    // Tool entries switch from another route to the Proxy workbench.
    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    app.click(cx, "network-load");
    app.wait(cx, |s| {
        s.route == Route::Proxy && s.network_tool_active(NetworkTool::Load)
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("load-url").value(), Some("http://127.0.0.1:8081/"));
    })
    .unwrap();
    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    check(cx, NetworkTool::Load, false);
}

#[gpui_kit::test]
fn network_tool_back_icon_returns_to_sessions(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 1220., 790.);
    let back_label = cx.update(|cx| {
        app.view
            .read(cx)
            .locale()
            .text("Back to sessions", "返回会话")
    });
    for tool in crate::inspector::NetworkTool::ALL {
        app.click(cx, tool.id());
        app.wait(cx, |s| s.network_tool_active(tool));
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let back = w.find("network-back");
            assert!(back.visible(), "{tool:?}");
            assert_eq!(back.label(), Some(back_label));
            assert_eq!(back.bounds().size.width, px(32.));
            assert_eq!(back.bounds().size.height, px(32.));
            w.hover("network-back", cx);
        })
        .unwrap();
        app.click(cx, "network-back");
        app.wait(cx, |s| s.route == Route::Proxy && !s.in_network_tool());
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("network-back").is_none());
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn narrow_rail_keeps_tools_reachable(cx: &mut TestAppContext) {
    use crate::inspector::NetworkTool;
    let app = Harness::sized(cx, 480., 320.);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        for (_, id, _) in crate::ROUTES {
            let snap = w.find(id);
            let bounds = snap.bounds();
            assert!(
                snap.visible()
                    && bounds.left() >= px(0.)
                    && bounds.right() <= px(44.)
                    && bounds.bottom() <= px(320.),
                "{id}: {bounds:?}"
            );
            assert!(bounds.size.height >= px(18.), "{id} too short: {bounds:?}");
        }
        for tool in NetworkTool::ALL {
            let snap = w.find(tool.id());
            let bounds = snap.bounds();
            assert!(
                snap.visible()
                    && bounds.left() >= px(0.)
                    && bounds.right() <= px(44.)
                    && bounds.bottom() <= px(320.),
                "{tool:?}: {bounds:?}"
            );
            assert!(
                bounds.size.height >= px(18.),
                "{tool:?} too short: {bounds:?}"
            );
        }
    })
    .unwrap();
    for tool in NetworkTool::ALL {
        app.click(cx, tool.id());
        app.wait(cx, |s| s.network_tool_active(tool));
        app.click(cx, tool.id());
        app.wait(cx, |s| s.route == Route::Proxy && !s.in_network_tool());
    }
}

fn seed_completed_report(cx: &mut TestAppContext, app: &Harness) -> (usize, u64) {
    let mut source = None;
    cx.update_window(app.window, |_, w, cx| {
        app.view.update(cx, |s, cx| {
            s.toggle_network_tool(crate::inspector::NetworkTool::Load, w, cx);
            let generation = s.seed_completed_load_report_for_test();
            s.record_issue(
                Issue::new(Fault::Event, "Synthetic completed load report").for_load(generation),
                true,
                w,
                cx,
            );
            source = s
                .notifications
                .load_report_entry_id_for_test(generation)
                .map(|id| (id, generation));
        });
    })
    .unwrap();
    source.expect("synthetic report notification must be recorded")
}

fn open_report_from_history(cx: &mut TestAppContext, app: &Harness, id: usize) {
    app.click(cx, "notifications");
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let source = w.find(("load-report", id));
        assert!(source.visible(), "source report action must be visible");
        w.click(("load-report", id), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn assert_report_reading_and_tab_to_return(cx: &mut TestAppContext, app: &Harness) {
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("load-report-heading").visible());
        assert_eq!(w.find("load-report-heading").focused(), Some(true));
        assert!(w.find("load-report-summary").visible());
        w.press("tab", cx);
        assert_eq!(w.find("load-report-return").focused(), Some(true));
    })
    .unwrap();
}

fn return_with_escape(cx: &mut TestAppContext, app: &Harness) {
    cx.update_window(app.window, |_, w, cx| {
        w.press("escape", cx);
        assert!(
            app.view.read(cx).notifications.open,
            "Escape must return to notification history synchronously"
        );
    })
    .unwrap();
    cx.run_until_parked();
}

fn return_with_button(cx: &mut TestAppContext, app: &Harness, generation: u64) {
    app.click(cx, "load-report-return");
    app.wait(cx, |s| s.notifications.open);
    cx.update(|cx| {
        let s = app.view.read(cx);
        println!(
            "return-button state open={} generation={} active={} focus_pending={}",
            s.notifications.open,
            generation,
            s.has_load_report(generation),
            s.notifications.focus_on_open.is_some()
        );
    });
}

fn assert_source_visible_and_close_history(
    cx: &mut TestAppContext,
    app: &Harness,
    id: usize,
    generation: u64,
) {
    cx.update_window(app.window, |_, w, cx| w.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let state = app.view.read(cx);
        let index = state
            .notifications
            .load_report_entry_index(id, generation)
            .expect("same report generation must remain in notification history");
        let viewport_bounds = state.notifications.history_scroll.bounds();
        let row_bounds = state
            .notifications
            .history_scroll
            .bounds_for_item(index)
            .expect("report row must have current scroll layout bounds");
        let offset = state.notifications.history_scroll.offset();
        let painted_row_top = row_bounds.top() + offset.y;
        let painted_row_bottom = row_bounds.bottom() + offset.y;
        let source = w.find(("load-report", id));
        let source_bounds = source.bounds();
        let window_bounds = w.bounds();
        println!(
            "return-frame generation={generation} open={} active={} row_index={index} offset={offset:?} row={row_bounds:?} painted_row=({painted_row_top:?},{painted_row_bottom:?}) viewport={viewport_bounds:?} action={source_bounds:?} window={window_bounds:?} bell_focus={:?}",
            state.notifications.open,
            state.has_load_report(generation),
            w.try_find("notifications").map(|bell| bell.focused())
        );
        assert!(source.visible(), "returned notification must be painted");
        assert_eq!(source.focused(), Some(true));
        assert!(
            painted_row_top >= viewport_bounds.top()
                && painted_row_bottom <= viewport_bounds.bottom()
                && row_bounds.left() >= viewport_bounds.left()
                && row_bounds.right() <= viewport_bounds.right(),
            "returned report row is outside its scroll viewport: {row_bounds:?} vs {viewport_bounds:?}"
        );
        assert!(source_bounds.top() >= viewport_bounds.top()
            && source_bounds.bottom() <= viewport_bounds.bottom()
            && source_bounds.left() >= viewport_bounds.left()
            && source_bounds.right() <= viewport_bounds.right());
        assert!(painted_row_top >= window_bounds.top()
            && painted_row_bottom <= window_bounds.bottom()
            && row_bounds.left() >= window_bounds.left()
            && row_bounds.right() <= window_bounds.right());
        assert!(state.has_load_report(generation));
    })
    .unwrap();
    close_history_with_escape(cx, app);
}

fn close_history_with_escape(cx: &mut TestAppContext, app: &Harness) {
    cx.update_window(app.window, |_, w, cx| {
        w.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(!app.view.read(cx).notifications.open);
        assert_eq!(w.find("notifications").focused(), Some(true));
    })
    .unwrap();
}

fn insert_synthetic_history(cx: &mut TestAppContext, app: &Harness, count: usize) {
    cx.update_window(app.window, |_, w, cx| {
        app.view.update(cx, |s, cx| {
            assert!(!s.notifications.open);
            for index in 0..count {
                s.record_issue(
                    Issue::new(Fault::Event, format!("Synthetic inserted notice {index}")),
                    true,
                    w,
                    cx,
                );
            }
        });
    })
    .unwrap();
    cx.run_until_parked();
}

fn assert_insert_control_starts_offscreen(
    cx: &mut TestAppContext,
    width: f32,
    height: f32,
    expected_id: usize,
    expected_generation: u64,
) {
    let control = Harness::sized(cx, width, height);
    let (id, generation) = seed_completed_report(cx, &control);
    assert_eq!((id, generation), (expected_id, expected_generation));
    insert_synthetic_history(cx, &control, 20);
    control.click(cx, "notifications");
    cx.update_window(control.window, |_, w, cx| {
        w.render_frame(cx);
        let state = control.view.read(cx);
        let index = state.notifications.load_report_entry_index(id, generation).unwrap();
        let viewport = state.notifications.history_scroll.bounds();
        let row = state.notifications.history_scroll.bounds_for_item(index).unwrap();
        let offset = state.notifications.history_scroll.offset();
        println!(
            "insert-control generation={generation} row_index={index} offset={offset:?} row={row:?} viewport={viewport:?}"
        );
        assert_eq!(offset.y, px(0.), "control must keep the initial scroll offset");
        assert!(
            row.bottom() > viewport.bottom() || row.top() < viewport.top(),
            "control must prove the report row starts outside the list viewport: {row:?} vs {viewport:?}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn workbench_report_click_return_880(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 880., 540.);
    let (id, generation) = seed_completed_report(cx, &app);
    open_report_from_history(cx, &app, id);
    assert_report_reading_and_tab_to_return(cx, &app);
    return_with_button(cx, &app, generation);
    assert_source_visible_and_close_history(cx, &app, id, generation);
}

fn workbench_report_return_insert(cx: &mut TestAppContext, width: f32, height: f32) {
    let app = Harness::sized(cx, width, height);
    let (id, generation) = seed_completed_report(cx, &app);
    assert_insert_control_starts_offscreen(cx, width, height, id, generation);
    open_report_from_history(cx, &app, id);

    // The history popover is closed while the synthetic entries are inserted,
    // so the return callback must resolve the source ID in its new row order.
    insert_synthetic_history(cx, &app, 20);
    assert!(cx.update(|cx| {
        app.view
            .read(cx)
            .notifications
            .has_load_report_entry(id, generation)
    }));
    assert_report_reading_and_tab_to_return(cx, &app);
    return_with_escape(cx, &app);
    assert_source_visible_and_close_history(cx, &app, id, generation);
}

#[gpui_kit::test]
fn workbench_report_return_insert_880(cx: &mut TestAppContext) {
    workbench_report_return_insert(cx, 880., 540.);
}

#[gpui_kit::test]
fn workbench_report_return_insert_1220(cx: &mut TestAppContext) {
    workbench_report_return_insert(cx, 1220., 790.);
}

fn workbench_report_expired_return(cx: &mut TestAppContext, width: f32, height: f32) {
    let app = Harness::sized(cx, width, height);
    let (id, generation) = seed_completed_report(cx, &app);
    open_report_from_history(cx, &app, id);
    assert_report_reading_and_tab_to_return(cx, &app);
    cx.update_window(app.window, |_, _, cx| {
        app.view
            .update(cx, |s, _| s.expire_load_report_for_test(generation));
    })
    .unwrap();
    return_with_escape(cx, &app);
    // Kit moves focus into a controlled popover after its first frame.
    cx.update_window(app.window, |_, w, cx| w.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let s = app.view.read(cx);
        assert!(s.notifications.open);
        assert!(s.notifications.has_load_report_entry(id, generation));
        assert!(!s.has_load_report(generation));
        let title = w.find(("notification-title", id));
        assert!(title.visible());
        assert_eq!(title.focused(), Some(true));
        let note = ElementId::from(("load-report-expired", id));
        assert!(gpui_kit::base::test_support::texts(w).iter().any(|text| {
            text.path().contains(&note)
                && text.visible()
                && !text.is_alternative()
                && text.text() == "报告已过期。需要新报告时，请重新运行压测。"
        }));
        let action = w.find(("load-report", id));
        assert!(action.visible());
        assert_eq!(action.disabled(), Some(true));
        w.click(("load-report", id), cx);
        w.render_frame(cx);
        assert!(app.view.read(cx).notifications.open);
        assert_eq!(w.find(("notification-title", id)).focused(), Some(true));
        assert!(w.try_find("load-report-return").is_none());
    })
    .unwrap();
    close_history_with_escape(cx, &app);
}

#[gpui_kit::test]
fn workbench_report_expired_return_880(cx: &mut TestAppContext) {
    workbench_report_expired_return(cx, 880., 540.);
}

#[gpui_kit::test]
fn workbench_report_click_return_1220(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 1220., 790.);
    let (id, generation) = seed_completed_report(cx, &app);
    open_report_from_history(cx, &app, id);
    assert_report_reading_and_tab_to_return(cx, &app);
    return_with_button(cx, &app, generation);
    assert_source_visible_and_close_history(cx, &app, id, generation);
}

#[gpui_kit::test]
fn workbench_report_expired_return_1220(cx: &mut TestAppContext) {
    workbench_report_expired_return(cx, 1220., 790.);
}

#[gpui_kit::test]
fn workbench_report_evicted_return_880(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 880., 540.);
    let (id, generation) = seed_completed_report(cx, &app);
    open_report_from_history(cx, &app, id);
    insert_synthetic_history(cx, &app, 32);
    assert!(!cx.update(|cx| {
        app.view
            .read(cx)
            .notifications
            .has_load_report_entry(id, generation)
    }));
    return_with_button(cx, &app, generation);
    cx.update_window(app.window, |_, w, cx| w.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(app.view.read(cx).notifications.open);
        let heading = w.find("notification-history-heading");
        assert!(heading.visible());
        assert_eq!(heading.focused(), Some(true));
        assert!(w.try_find(("load-report", id)).is_none());
    })
    .unwrap();
    close_history_with_escape(cx, &app);
}

#[gpui_kit::test]
fn workbench_report_context_switch_does_not_reopen_history_1220(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 1220., 790.);
    let (id, generation) = seed_completed_report(cx, &app);
    open_report_from_history(cx, &app, id);
    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(!app.view.read(cx).notifications.open);
        assert!(w.try_find("load-report-heading").is_none());
        let input = w.find("https-host");
        assert!(input.visible());
        w.click("https-host", cx);
        w.press("secondary-a", cx);
        w.input("synthetic-setting.example", cx);
        assert_eq!(
            w.find("https-host").value(),
            Some("synthetic-setting.example")
        );
        assert_eq!(w.find("https-host").focused(), Some(true));
        assert_eq!(w.find("notifications").focused(), Some(false));
        assert!(
            app.view
                .read(cx)
                .notifications
                .has_load_report_entry(id, generation)
        );
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(app.view.read(cx).route, Route::Settings);
        assert!(!app.view.read(cx).notifications.open);
        assert!(w.try_find("load-report-heading").is_none());
        assert_eq!(
            w.find("https-host").value(),
            Some("synthetic-setting.example")
        );
        assert_eq!(w.find("https-host").focused(), Some(true));
        assert_eq!(w.find("notifications").focused(), Some(false));
    })
    .unwrap();
}
