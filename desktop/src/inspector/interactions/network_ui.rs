use super::*;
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
    app.owner.state.traffic_store.blocking_lock().clear();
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
