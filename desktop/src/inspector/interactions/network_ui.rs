use super::*;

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
