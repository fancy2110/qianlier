use super::*;

#[gpui_kit::test]
fn slow_request_lookup_edit_return_and_clear(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 880., 540.);
    let mut fixture = proxy::mock::create_mock_traffic_records().remove(0);
    fixture.request.method = "GET".into();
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
    app.click(cx, "slow-0-GET localhost /metrics");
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
    app.click(cx, "network-stats");
    app.wait(cx, |s| s.ins.tools.report.is_some());
    app.owner.state.traffic_store.blocking_lock().clear();
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.total == 0 && s.ins.record.is_none());
}
