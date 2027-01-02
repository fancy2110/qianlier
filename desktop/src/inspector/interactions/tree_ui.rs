// Tree buckets, folding and selection through the native Workspace harness.
use super::super::list::host_title_for_width;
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

fn grouping_tls_record(id: &str, status: Option<u16>, start: u64) -> TrafficRecord {
    let TrafficRecord::Proxy(mut record) = failed_connect(id, start) else {
        unreachable!("synthetic TLS fixture is a proxy record")
    };
    if let Some(response) = record.response.as_mut() {
        response.status_code = status.unwrap_or_default();
        response.status_text = status.map_or_else(String::new, |code| code.to_string());
    }
    if status.is_none() {
        record.response = None;
    }
    TrafficRecord::Proxy(record)
}

fn click_visible_list_row(app: &Harness, cx: &mut TestAppContext, id: &str) -> String {
    let id = id.to_owned();
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let list_bounds = w.find("traffic-list").bounds();
        let row = w.within("traffic-list").find(id.clone());
        let row_bounds = row.bounds();
        let left = row_bounds.origin.x.max(list_bounds.origin.x);
        let top = row_bounds.origin.y.max(list_bounds.origin.y);
        let right = (row_bounds.origin.x + row_bounds.size.width)
            .min(list_bounds.origin.x + list_bounds.size.width);
        let bottom = (row_bounds.origin.y + row_bounds.size.height)
            .min(list_bounds.origin.y + list_bounds.size.height);
        assert!(
            right > left && bottom > top,
            "row must intersect traffic-list: {id}"
        );
        let x = (left + right) / 2.;
        let y = (top + bottom) / 2.;
        let label = row.label().unwrap_or_default().to_owned();
        w.within("traffic-list").click_at(
            id,
            gpui_kit::point(x - row_bounds.origin.x, y - row_bounds.origin.y),
            cx,
        );
        label
    })
    .unwrap()
}

fn tunnel_group_is_folded(cx: &mut TestAppContext, app: &Harness, id: &str) -> bool {
    cx.update(|cx| {
        let state = app.view.read(cx);
        let group = state
            .ins
            .rows
            .iter()
            .find(|row| row.id == id)
            .expect("group remains projected");
        state
            .ins
            .groups
            .is_folded(group.group_key().expect("group key"))
    })
}

fn run_tls_group_case(
    cx: &mut TestAppContext,
    width: f32,
    height: f32,
    case: &'static str,
    codes: [Option<u16>; 2],
) {
    let app = Harness::sized(cx, width, height);
    let chinese = width < 1000.;
    cx.update(|cx| {
        gpui_kit::component::Theme::change(
            if chinese {
                gpui_kit::component::ThemeMode::Light
            } else {
                gpui_kit::component::ThemeMode::Dark
            },
            None,
            cx,
        )
    });
    if cx.update(|cx| app.view.read(cx).chinese) != chinese {
        app.click(cx, "locale");
    }
    let first = format!("group-{case}-a");
    let second = format!("group-{case}-b");
    let store = &app.owner.state.traffic_store;
    store
        .blocking_lock()
        .add_traffic_record(grouping_tls_record(&first, codes[0], 20));
    store
        .blocking_lock()
        .add_traffic_record(grouping_tls_record(&second, codes[1], 10));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| {
        s.ins.rows.iter().any(|row| row.id == first)
            && s.ins.rows.iter().any(|row| row.id == second)
    });
    app.dispatch(cx, DesktopCommand::ToggleTree);
    app.wait(cx, |s| {
        s.ins.rows.iter().any(|row| row.record_type == "Group")
    });
    let group_id = cx.update(|cx| {
        app.view
            .read(cx)
            .ins
            .rows
            .iter()
            .find(|row| {
                matches!(
                    row.group_key(),
                    Some(crate::inspector::tree::GroupKey::Tunnel(_))
                )
            })
            .expect("folded TLS group")
            .id
            .clone()
    });
    let folded_label = cx
        .update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let group = w.within("traffic-list").find(group_id.clone());
            assert!(group.expanded().is_some(), "group reports its child state");
            group.label().unwrap_or_default().to_owned()
        })
        .unwrap();
    assert!(
        !folded_label.contains("525") && !folded_label.contains("526"),
        "folded {case} summary must not claim a common code: {folded_label}"
    );
    assert!(
        tunnel_group_is_folded(cx, &app, &group_id),
        "initial model state must be folded"
    );
    app.click(cx, group_id.clone());
    app.wait(cx, |s| {
        s.ins.rows.iter().any(|row| row.id == first)
            && s.ins.rows.iter().any(|row| row.id == second)
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.within("traffic-list").find(first.clone()).visible());
        assert!(w.within("traffic-list").find(second.clone()).visible());
    })
    .unwrap();

    assert!(
        !tunnel_group_is_folded(cx, &app, &group_id),
        "group expanded after one click"
    );
    for (id, expected) in [(&first, codes[0]), (&second, codes[1])] {
        let label = click_visible_list_row(&app, cx, id);
        let dispatched = cx.update(|cx| {
            let state = app.view.read(cx);
            (
                state.ins.selected.clone(),
                state
                    .ins
                    .record
                    .as_deref()
                    .and_then(qianlier::model::traffic::record_id)
                    .map(str::to_owned),
            )
        });
        println!(
            "GROUP_DISPATCH case={case} id={id} selected={:?} loaded={:?} label={label:?}",
            dispatched.0, dispatched.1
        );
        app.wait(cx, |s| {
            s.ins.selected == *id
                && s.ins
                    .record
                    .as_deref()
                    .and_then(qianlier::model::traffic::record_id)
                    == Some(id.as_str())
        });
        let observed = cx.update(|cx| {
            let state = app.view.read(cx);
            let record = state.ins.record.as_deref().expect("loaded clicked record");
            let raw = record
                .as_proxy()
                .and_then(|proxy| proxy.response.as_ref())
                .map(|response| response.status_code);
            let stage = record
                .as_proxy()
                .map(qianlier::model::status::ConnectionStage::from_proxy)
                .unwrap_or_default();
            (
                state.ins.selected.clone(),
                qianlier::model::traffic::record_id(record).map(str::to_owned),
                raw,
                stage,
            )
        });
        assert_eq!(observed.0, *id);
        assert_eq!(observed.1.as_deref(), Some(id.as_str()));
        assert_eq!(observed.2, expected);
        assert_eq!(
            observed.3,
            qianlier::model::status::ConnectionStage::ConnectClientTlsFailed
        );
        match expected {
            Some(code) => assert!(
                label.contains(&code.to_string()),
                "real response code is retained: {label}"
            ),
            None => assert!(
                !label.contains("525"),
                "missing response must not display fallback 525: {label}"
            ),
        }
        println!(
            "GROUP_LOADED case={case} id={id} raw={:?} stage={:?} selected={} loaded={:?}",
            observed.2, observed.3, observed.0, observed.1
        );
    }
    app.click(cx, group_id.clone());
    app.wait(cx, |s| {
        !s.ins
            .rows
            .iter()
            .any(|row| row.id == first || row.id == second)
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.within("traffic-list").find(group_id.clone()).visible());
    })
    .unwrap();
    assert!(
        tunnel_group_is_folded(cx, &app, &group_id),
        "one click folds the group"
    );
}

#[gpui_kit::test]
fn group_missing_codes_880x540_chinese(cx: &mut TestAppContext) {
    run_tls_group_case(cx, 880., 540., "missing-880", [None, None]);
}
#[gpui_kit::test]
fn group_missing_codes_1220x790_english(cx: &mut TestAppContext) {
    run_tls_group_case(cx, 1220., 790., "missing-1220", [None, None]);
}
#[gpui_kit::test]
fn group_mixed_525_missing_880x540_chinese(cx: &mut TestAppContext) {
    run_tls_group_case(cx, 880., 540., "partial-880", [Some(525), None]);
}
#[gpui_kit::test]
fn group_mixed_525_missing_1220x790_english(cx: &mut TestAppContext) {
    run_tls_group_case(cx, 1220., 790., "partial-1220", [Some(525), None]);
}
#[gpui_kit::test]
fn group_different_525_526_880x540_chinese(cx: &mut TestAppContext) {
    run_tls_group_case(cx, 880., 540., "different-880", [Some(525), Some(526)]);
}
#[gpui_kit::test]
fn group_different_525_526_1220x790_english(cx: &mut TestAppContext) {
    run_tls_group_case(cx, 1220., 790., "different-1220", [Some(525), Some(526)]);
}

fn failed_connect_for_host(id: &str, host: &str, port: u16, start: u64) -> TrafficRecord {
    let TrafficRecord::Proxy(mut record) = failed_connect(id, start) else {
        unreachable!("the synthetic helper constructs proxy rows")
    };
    record.request.host = Some(host.to_owned());
    record.request.uri = format!("https://{host}:{port}");
    record.request.path.clear();
    TrafficRecord::Proxy(record)
}

fn selected_proxy_identity(cx: &mut TestAppContext, app: &Harness) -> (String, String, String) {
    cx.update(|cx| {
        let view = app.view.read(cx);
        let selected = view.ins.selected.clone();
        let Some(record) = view.ins.record.as_ref() else {
            return (selected, String::new(), String::new());
        };
        match &**record {
            TrafficRecord::Proxy(record) => (
                selected,
                record.request.host.clone().unwrap_or_default(),
                record.request.uri.clone(),
            ),
            _ => (selected, String::new(), String::new()),
        }
    })
}

fn exercise_long_host_title_identity(cx: &mut TestAppContext, width: f32, height: f32) {
    let alpha = "shared-very-long-prefix-alpha.example.test";
    let beta = "shared-very-long-prefix-beta.example.test";
    let short = "short.example.test";
    let app = Harness::sized(cx, width, height);
    let store = &app.owner.state.traffic_store;
    for (id, host, port, start) in [
        ("title-alpha-first", alpha, 443, 200),
        ("title-alpha-second", alpha, 443, 201),
        ("title-beta-first", beta, 443, 100),
        ("title-beta-second", beta, 443, 101),
        ("title-short-first", short, 8443, 300),
        ("title-short-second", short, 8443, 301),
    ] {
        store
            .blocking_lock()
            .add_traffic_record(failed_connect_for_host(id, host, port, start));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |state| {
        state.ins.rows.iter().filter(|row| row.is_entity()).count() == 6
    });
    let tree_enabled = cx.update(|cx| app.view.read(cx).ins.tree);
    if !tree_enabled {
        app.dispatch(cx, DesktopCommand::ToggleTree);
    }
    app.wait(cx, |state| {
        state.ins.tree
            && state.ins.rows.len() == 6
            && state.ins.rows.iter().filter(|row| row.depth == 0).count() == 3
    });

    let host_groups = cx.update(|cx| {
        app.view
            .read(cx)
            .ins
            .rows
            .iter()
            .filter(|row| row.depth == 0 && row.record_type == "Group")
            .filter_map(|row| {
                row.host.as_deref().map(|host| {
                    (
                        host.to_owned(),
                        (
                            row.id.clone(),
                            row.display_title
                                .clone()
                                .expect("host groups carry display title candidates"),
                        ),
                    )
                })
            })
            .collect::<std::collections::HashMap<_, _>>()
    });
    assert_eq!(host_groups.len(), 3);
    assert!(host_groups.contains_key(alpha));
    assert!(host_groups.contains_key(beta));
    assert!(host_groups.contains_key(short));

    let tunnel_buckets = cx.update(|cx| {
        app.view
            .read(cx)
            .ins
            .rows
            .iter()
            .filter(|row| row.depth == 1 && row.record_type == "Group")
            .filter_map(|row| {
                row.host
                    .as_deref()
                    .map(|host| (host.to_owned(), row.id.clone()))
            })
            .collect::<std::collections::HashMap<_, _>>()
    });
    assert_eq!(tunnel_buckets.len(), 3);
    assert!(tunnel_buckets.contains_key(alpha));
    assert!(tunnel_buckets.contains_key(beta));
    assert!(tunnel_buckets.contains_key(short));

    cx.update_window(app.window, |_, window, cx| {
        window.render_frame(cx);
        let list_bounds = window.find("traffic-list").bounds();
        let mut displayed = std::collections::HashMap::new();
        for host in [alpha, beta, short] {
            let (group_id, candidates) = &host_groups[host];
            let row = window.find(group_id.clone());
            let title = window.find(format!("group-title-{group_id}"));
            assert!(row.visible(), "host row is visible: {host}");
            assert!(title.visible(), "host title is visible: {host}");
            assert!(row.label().is_some_and(|label| label.contains(host)));
            assert!(row.bounds().right() <= list_bounds.right());
            assert!(title.bounds().size.width > px(0.));
            assert!(title.bounds().right() <= row.bounds().right());
            let title_text = host_title_for_width(candidates, title.bounds().size.width, window);
            let distinguishing_fragment = if host == alpha {
                "alpha"
            } else if host == beta {
                "beta"
            } else {
                "short"
            };
            assert!(
                title_text.contains(distinguishing_fragment),
                "visible title keeps the real distinguishing host fragment: {title_text}"
            );
            displayed.insert(host, title_text);
        }
        assert_ne!(displayed[alpha], displayed[beta]);
        assert_eq!(displayed[short], short);
    })
    .unwrap();

    let port_bucket = tunnel_buckets[short].clone();
    cx.update_window(app.window, |_, window, cx| {
        window.render_frame(cx);
        let row = window.find(port_bucket.clone());
        assert!(row.visible());
        assert!(row.label().is_some_and(|label| label.contains(":8443")));
        assert!(row.bounds().right() <= window.find("traffic-list").bounds().right());
    })
    .unwrap();

    for (host, bucket) in [
        (alpha, tunnel_buckets[alpha].clone()),
        (beta, tunnel_buckets[beta].clone()),
    ] {
        app.click(cx, bucket);
        app.wait(cx, |state| {
            state
                .ins
                .rows
                .iter()
                .filter(|row| {
                    row.depth >= 2
                        && row.record_type == "Proxy"
                        && row.host.as_deref() == Some(host)
                })
                .count()
                == 2
        });
        let leaves = cx.update(|cx| {
            app.view
                .read(cx)
                .ins
                .rows
                .iter()
                .filter(|row| {
                    row.depth >= 2
                        && row.record_type == "Proxy"
                        && row.host.as_deref() == Some(host)
                })
                .map(|row| row.id.clone())
                .collect::<Vec<_>>()
        });
        assert_eq!(leaves.len(), 2);
        app.click(cx, leaves[0].clone());
        app.wait(cx, |state| {
            state.ins.selected == leaves[0] && state.ins.record.is_some()
        });
        assert_eq!(
            selected_proxy_identity(cx, &app),
            (
                leaves[0].clone(),
                host.to_owned(),
                format!("https://{host}:443")
            )
        );

        cx.update_window(app.window, |_, window, cx| window.press("down", cx))
            .unwrap();
        app.wait(cx, |state| {
            state.ins.selected == leaves[1] && state.ins.record.is_some()
        });
        assert_eq!(
            selected_proxy_identity(cx, &app),
            (
                leaves[1].clone(),
                host.to_owned(),
                format!("https://{host}:443")
            )
        );
    }
}

#[gpui_kit::test]
fn long_host_title_identity_at_880x540(cx: &mut TestAppContext) {
    exercise_long_host_title_identity(cx, 880., 540.);
}

#[gpui_kit::test]
fn long_host_title_identity_at_1220x790(cx: &mut TestAppContext) {
    exercise_long_host_title_identity(cx, 1220., 790.);
}
