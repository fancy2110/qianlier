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

#[gpui_kit::test]
fn tree_bucket_keyboard_fold_and_group_headers_keep_the_selected_session(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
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
    let bucket = cx.update(|cx| app.view.read(cx).ins.rows[1].id.clone());
    app.click(cx, bucket);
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
