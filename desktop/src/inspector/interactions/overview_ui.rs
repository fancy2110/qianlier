use super::*;
use gpui_kit::Focusable;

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

fn capture_record(destination: &str, value: u8) -> TrafficRecord {
    TrafficRecord::Capture(qianlier::model::traffic::RawTraffic {
        timestamp: i64::from(value),
        source: "local".into(),
        destination: destination.into(),
        protocol: "UDP".into(),
        size: 16,
        metadata: Default::default(),
        raw_bytes: vec![value; 16],
        captured_length: 16,
        truncated: false,
        layers: vec![],
    })
}

fn route_stage_log(stage: &str, details: impl std::fmt::Display) {
    use std::io::Write;
    if let Some(path) = std::env::var_os("QIANLIER_ROUTE_STAGE_LOG") {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .expect("open route stage evidence log");
        writeln!(file, "stage={stage} {details}").expect("write route stage evidence log");
    }
    println!("ROUTE_STAGE stage={stage} {details}");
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
fn capture_round_trip_preserves_proxy_context(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    for (key, id) in [
        ("http-json-200", "capture-context-a"),
        ("connect-passthrough", "capture-context-b"),
        ("http-json-200", "capture-context-c"),
    ] {
        add_record(&app, fixture_record(key, id));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 3);
    app.click(cx, "capture-context-b");
    app.wait(cx, |s| {
        s.ins.selected == "capture-context-b" && s.ins.record.is_some()
    });
    app.click(cx, "Timing");
    app.wait(cx, |s| s.ins.tab == 3);
    cx.update_window(app.window, |_, w, cx| {
        w.click("traffic-query", cx);
        w.input("proxy-context-no-match", cx);
        app.view.read(cx).notes.clone().update(cx, |n, cx| {
            n.set_value("proxy context note", w, cx);
        });
        app.view.read(cx).tags.clone().update(cx, |t, cx| {
            t.set_value("proxy, context", w, cx);
        });
    })
    .unwrap();
    app.wait(cx, |s| s.ins.rows.is_empty() && s.ins.record.is_some());
    cx.update(|cx| {
        app.view.update(cx, |s, _| {
            s.ins.filters.favorites_only = true;
            s.ins.filters.favorites = Arc::new(["capture-context-b".to_owned()].into());
        });
    });
    let (list_scroll, detail_scroll) = cx.update(|cx| {
        let s = app.view.read(cx);
        (s.ins.scroll.clone(), s.ins.navigation.scroll.clone())
    });
    cx.update(|cx| {
        app.view.update(cx, |s, _| {
            s.pages.capture.use_synthetic_interfaces(&[]);
        });
    });
    app.click(cx, "Capture");
    app.wait(cx, |s| {
        s.route == Route::Capture && s.pages.capture.test_load_succeeded()
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert!(s.ins.selected.is_empty());
        assert!(s.ins.record.is_none());
        assert!(s.query.read(cx).value().is_empty());
        assert!(!s.ins.filters.favorites_only);
    });
    cx.update_window(app.window, |_, w, cx| {
        w.click("traffic-query", cx);
        w.input("capture-route-query", cx);
    })
    .unwrap();
    app.wait(cx, |s| s.ins.rows.is_empty());
    cx.update(|cx| {
        assert_eq!(
            app.view.read(cx).query.read(cx).value(),
            "capture-route-query"
        );
    });

    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy
            && s.ins.selected == "capture-context-b"
            && s.ins.record.is_some()
            && s.ins.tab == 3
            && s.ins.rows.is_empty()
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.query.read(cx).value(), "proxy-context-no-match");
        assert!(s.ins.filters.favorites_only);
        assert!(s.ins.filters.favorites.contains("capture-context-b"));
        assert!(std::rc::Rc::ptr_eq(&list_scroll.0, &s.ins.scroll.0));
        assert!(std::rc::Rc::ptr_eq(
            &detail_scroll.0,
            &s.ins.navigation.scroll.0
        ));
        assert_eq!(s.notes.read(cx).value(), "proxy context note");
        assert_eq!(s.tags.read(cx).value(), "proxy, context");
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("traffic-query").focused(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
fn capture_context_restores_packet_selection_query_and_byte_position(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    for value in 0..32u8 {
        add_record(
            &app,
            capture_record("capture-context-needle.example", value),
        );
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.scope_ready);
    cx.update(|cx| {
        app.view.update(cx, |s, _| {
            s.pages.capture.use_synthetic_interfaces(&[]);
        });
    });
    app.click(cx, "Capture");
    app.wait(cx, |s| {
        s.route == Route::Capture && s.pages.capture.test_load_succeeded() && s.ins.rows.len() == 32
    });
    let selected = cx.update(|cx| {
        let view = app.view.read(cx);
        view.ins.rows[15].id.clone()
    });
    cx.update(|cx| {
        app.view.update(cx, |s, _| {
            s.ins
                .scroll
                .scroll_to_item(15, gpui_kit::ScrollStrategy::Top);
        });
    });
    cx.update_window(app.window, |_, w, cx| w.render_frame(cx))
        .unwrap();
    app.click(cx, selected.clone());
    app.wait(cx, |s| {
        s.ins.selected == selected
            && matches!(s.ins.record.as_deref(), Some(TrafficRecord::Capture(_)))
    });
    cx.update_window(app.window, |_, w, cx| {
        w.click(("hex", 5usize), cx);
        assert_eq!(w.find(("hex", 5usize)).checked(), Some(true));
    })
    .unwrap();
    cx.update_window(app.window, |_, w, cx| {
        w.click("traffic-query", cx);
        w.input("capture-context-needle", cx);
    })
    .unwrap();
    app.wait(cx, |s| s.ins.rows.len() == 32 && s.ins.selected == selected);
    cx.update(|cx| {
        app.view.update(cx, |s, _| {
            s.ins.filters.oldest_first = true;
            s.ins
                .scroll
                .scroll_to_item(15, gpui_kit::ScrollStrategy::Top);
        });
    });
    let (list_scroll, detail_scroll) = cx.update(|cx| {
        let s = app.view.read(cx);
        (s.ins.scroll.clone(), s.ins.navigation.scroll.clone())
    });
    let visible_before = cx
        .update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            vec![w.find(SharedString::from(selected.clone())).visible()]
        })
        .unwrap();

    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    app.click(cx, "Capture");
    app.wait(cx, |s| {
        s.route == Route::Capture
            && s.ins.selected == selected
            && matches!(s.ins.record.as_deref(), Some(TrafficRecord::Capture(_)))
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert!(s.pages.capture.test_load_succeeded());
        assert_eq!(s.query.read(cx).value(), "capture-context-needle");
        assert!(s.ins.filters.oldest_first);
        assert!(std::rc::Rc::ptr_eq(&list_scroll.0, &s.ins.scroll.0));
        assert!(std::rc::Rc::ptr_eq(
            &detail_scroll.0,
            &s.ins.navigation.scroll.0
        ));
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find(("hex", 5usize)).checked(), Some(true));
        assert_eq!(w.find("Capture").focused(), Some(true));
        let visible_after = vec![w.find(SharedString::from(selected.clone())).visible()];
        assert_eq!(visible_after, visible_before);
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

fn route_selection_joint_case(cx: &mut TestAppContext, width: f32, height: f32) {
    let app = Harness::sized(cx, width, height);
    route_stage_log("window", format!("size={}x{}", width as u32, height as u32));
    let first = "route-joint-a";
    let second = "route-joint-b";
    let mut insertion_generation = None;
    for (id, path) in [(first, "/route-joint/a"), (second, "/route-joint/b")] {
        let mut record = fixture_record("http-json-200", id);
        let TrafficRecord::Proxy(inner) = &mut record else {
            panic!("the HTTP fixture must be a proxy record");
        };
        inner.request.host = Some("route-joint.example.test".into());
        inner.request.path = path.into();
        inner.request.uri = format!("http://route-joint.example.test{path}");
        inner.metadata.notes = Some(format!("saved-note-{id}"));
        inner.metadata.tags = vec![format!("saved-tag-{id}")];
        let dataset_before = cx.update(|cx| app.view.read(cx).ins.dataset);
        let (count_before, ids_before, generation_before, change_before) = cx.update(|_| {
            let store = app.owner.state.traffic_store.blocking_lock();
            (
                store.len(),
                store
                    .hot_records()
                    .iter()
                    .filter_map(|stored| {
                        qianlier::model::traffic::record_id(stored).map(str::to_owned)
                    })
                    .collect::<Vec<_>>(),
                store.generation(),
                store.change_revision(),
            )
        });
        add_record(&app, record);
        let (count_after, ids_after, identities_after, generation_after, change_after) =
            cx.update(|_| {
                let store = app.owner.state.traffic_store.blocking_lock();
                let identities = store
                    .hot_records()
                    .iter()
                    .filter_map(|stored| {
                        let stored_id = qianlier::model::traffic::record_id(stored)?.to_owned();
                        Some((
                            stored_id.clone(),
                            Arc::as_ptr(stored) as usize,
                            store
                                .proxy_instance(&stored_id)
                                .map(|instance| format!("{instance:?}")),
                        ))
                    })
                    .collect::<Vec<_>>();
                (
                    store.len(),
                    store
                        .hot_records()
                        .iter()
                        .filter_map(|stored| {
                            qianlier::model::traffic::record_id(stored).map(str::to_owned)
                        })
                        .collect::<Vec<_>>(),
                    identities,
                    store.generation(),
                    store.change_revision(),
                )
            });
        let present_after_call = ids_after.iter().any(|stored_id| stored_id == id);
        route_stage_log(
            "insert",
            format!(
                "id={id} path={path} present_after_call={present_after_call} count_before={count_before} count_after={count_after} ids_before={ids_before:?} ids_after={ids_after:?} identities_after={identities_after:?} dataset={dataset_before} generation_before={generation_before} generation_after={generation_after} change_before={change_before} change_after={change_after}"
            ),
        );
        assert!(
            present_after_call,
            "synthetic record {id} must be present in Store after insertion"
        );
        if let Some(previous_generation) = insertion_generation {
            assert_eq!(generation_after, previous_generation);
        } else {
            insertion_generation = Some(generation_after);
        }
    }
    let (
        ids_before_refresh,
        identities_before_refresh,
        dataset_before_refresh,
        generation_before_refresh,
    ) = cx.update(|cx| {
        let state = app.view.read(cx);
        let store = app.owner.state.traffic_store.blocking_lock();
        (
            store
                .hot_records()
                .iter()
                .filter_map(|record| qianlier::model::traffic::record_id(record).map(str::to_owned))
                .collect::<Vec<_>>(),
            store
                .hot_records()
                .iter()
                .filter_map(|record| {
                    let id = qianlier::model::traffic::record_id(record)?.to_owned();
                    Some((
                        id.clone(),
                        Arc::as_ptr(record) as usize,
                        store
                            .proxy_instance(&id)
                            .map(|instance| format!("{instance:?}")),
                    ))
                })
                .collect::<Vec<_>>(),
            state.ins.dataset,
            store.generation(),
        )
    });
    route_stage_log(
        "store-before-refresh",
        format!(
            "ids={ids_before_refresh:?} identities={identities_before_refresh:?} dataset={dataset_before_refresh} store_generation={generation_before_refresh}"
        ),
    );
    assert!(ids_before_refresh.iter().any(|id| id == first));
    assert!(ids_before_refresh.iter().any(|id| id == second));
    let first_pointer = identities_before_refresh
        .iter()
        .find(|row| row.0 == first)
        .map(|row| row.1)
        .expect("A Store Arc identity");
    let second_pointer = identities_before_refresh
        .iter()
        .find(|row| row.0 == second)
        .map(|row| row.1)
        .expect("B Store Arc identity");
    assert_ne!(
        first_pointer, second_pointer,
        "A and B must be distinct objects"
    );
    app.dispatch(cx, DesktopCommand::Refresh);
    let requested_revision = cx.update(|cx| app.view.read(cx).ins.revision);
    let callbacks_before = cx.update(|cx| {
        app.view
            .read(cx)
            .ins
            .refresh_stage_evidence
            .iter()
            .map(|evidence| {
                (
                    evidence.request_revision,
                    evidence.callback_order,
                    evidence.callback_accepted,
                )
            })
            .collect::<Vec<_>>()
    });
    route_stage_log(
        "refresh-request",
        format!("revision={requested_revision} prior_callbacks={callbacks_before:?}"),
    );
    app.wait(cx, |s| {
        s.ins
            .refresh_stage_evidence
            .iter()
            .any(|evidence| evidence.request_revision == requested_revision)
    });
    let refresh_evidence = cx.update(|cx| {
        app.view
            .read(cx)
            .ins
            .refresh_stage_evidence
            .iter()
            .find(|evidence| evidence.request_revision == requested_revision)
            .cloned()
            .expect("the dispatched refresh callback must leave stage evidence")
    });
    route_stage_log("refresh-result", format!("{refresh_evidence:?}"));
    let visible_rows = cx
        .update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let list = w.find("traffic-list");
            let rows = [first, second].map(|id| {
                let element = w.try_find(id);
                let found = element.is_some();
                let visible = element.map(|element| element.visible());
                (id, found, visible)
            });
            (list.visible(), format!("{:?}", list.bounds()), rows)
        })
        .unwrap();
    route_stage_log("visible-rows", format!("list_and_rows={visible_rows:?}"));
    for id in [first, second] {
        let inserted_pointer = identities_before_refresh
            .iter()
            .find(|row| row.0 == id)
            .map(|row| row.1)
            .expect("Store identity from immediately before Refresh");
        assert!(
            refresh_evidence.hot_records.iter().any(|row| row.0 == id),
            "Store hot snapshot must include {id}"
        );
        assert!(
            refresh_evidence
                .hot_records
                .iter()
                .any(|row| row.0 == id && row.1 == inserted_pointer),
            "Refresh must read the same Store object for {id}"
        );
        assert!(
            refresh_evidence.raw_rows.iter().any(|row| row.0 == id),
            "pre-filter refresh rows must include {id}"
        );
        assert!(
            refresh_evidence
                .projected_rows
                .iter()
                .any(|row| row.0 == id),
            "projected rows must include {id}"
        );
    }
    assert!(refresh_evidence.callback_accepted);
    assert_eq!(
        refresh_evidence.dataset_generation,
        generation_before_refresh
    );
    assert_eq!(refresh_evidence.query, "");
    assert!(!refresh_evidence.tree);
    assert_eq!(
        visible_rows
            .2
            .iter()
            .filter(|(_, _, visible)| *visible == Some(true))
            .count(),
        2,
        "both entity rows must be mounted and visible in the accepted refresh frame; per-row found and visible states: {:?}",
        visible_rows.2
    );
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.dispatch(cx, DesktopCommand::ToggleTree);
    app.wait(cx, |s| {
        s.ins.tree && s.ins.rows.iter().any(|row| row.record_type == "Group")
    });
    let group = "group-route-joint.example.test";
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let header = w.find(group);
        assert!(header.visible(), "group must be on screen before expansion");
        if header.expanded() == Some(false) {
            w.click(group, cx);
        }
    })
    .unwrap();
    app.wait(cx, |s| {
        s.ins.scope_ready
            && s.ins
                .rows
                .iter()
                .any(|row| row.is_entity() && row.id == first)
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.find(first).visible(),
            "A must be visible before selection"
        );
    })
    .unwrap();
    app.click(cx, first);
    app.wait(cx, |s| s.ins.selected == first && s.ins.record.is_some());

    app.choose(cx, "request-more", "标签");
    app.wait(cx, |s| s.ins.tab == 6);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let tags = w.find("edit-tags");
        assert!(tags.visible());
        w.click("edit-tags", cx);
        w.press("secondary-a", cx);
        w.input("draft-tag-a", cx);
        assert_eq!(w.find("edit-tags").value(), Some("draft-tag-a"));
    })
    .unwrap();
    app.choose(cx, "request-more", "备注");
    app.wait(cx, |s| s.ins.tab == 7);
    let notes_input =
        cx.update(|cx| gpui_kit::ElementId::from(("input", app.view.read(cx).notes.entity_id())));
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let notes = w.find(notes_input.clone());
        assert!(notes.visible());
        w.click(notes_input.clone(), cx);
        w.press("secondary-a", cx);
        w.input("draft-note-a", cx);
        assert_eq!(w.find(notes_input.clone()).value(), Some("draft-note-a"));
    })
    .unwrap();
    app.click(cx, "Timing");
    app.wait(cx, |s| s.ins.tab == 3);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let query = w.find("traffic-query");
        assert!(query.visible());
        w.click("traffic-query", cx);
        w.input("route-joint", cx);
        assert_eq!(w.find("traffic-query").value(), Some("route-joint"));
    })
    .unwrap();
    app.wait(cx, |s| {
        s.ins.scope_ready
            && s.ins.matched == 2
            && [first, second]
                .into_iter()
                .all(|id| s.ins.rows.iter().any(|row| row.is_entity() && row.id == id))
    });
    let (list_scroll, detail_scroll, dataset) = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.ins.scroll.clone(),
            s.ins.navigation.scroll.clone(),
            s.ins.dataset,
        )
    });
    let saved_before = stage5_store_metadata(&app, first);

    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy
            && s.ins.selected == first
            && s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id)
                == Some(first)
            && s.ins.tab == 3
            && s.ins.tree
            && s.ins.rows.iter().any(|row| row.id == first)
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        assert!(w.find("Proxy").visible());
        assert_eq!(w.find("Proxy").focused(), Some(true));
        assert!(
            w.find(first).visible(),
            "A remains visible after route return"
        );
    })
    .unwrap();
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.dataset, dataset);
        assert_eq!(s.query.read(cx).value(), "route-joint");
        assert_eq!(s.notes.read(cx).value(), "draft-note-a");
        assert_eq!(s.tags.read(cx).value(), "draft-tag-a");
        assert!(std::rc::Rc::ptr_eq(&list_scroll.0, &s.ins.scroll.0));
        assert!(std::rc::Rc::ptr_eq(
            &detail_scroll.0,
            &s.ins.navigation.scroll.0
        ));
    });
    assert_eq!(stage5_store_metadata(&app, first), saved_before);

    app.click(cx, group);
    app.wait(cx, |s| {
        s.ins.selected == first
            && s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id)
                == Some(first)
            && s.ins.rows.iter().all(|row| row.id != first)
    });
    app.click(cx, group);
    app.wait(cx, |s| {
        s.ins.selected == first && s.ins.rows.iter().any(|row| row.id == first)
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.find(first).visible(),
            "A must be visible before re-selection"
        );
    })
    .unwrap();
    app.click(cx, second);
    app.wait(cx, |s| {
        s.ins.selected == second
            && s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id)
                == Some(second)
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.notes.read(cx).value(), "saved-note-route-joint-b");
        assert_eq!(s.tags.read(cx).value(), "saved-tag-route-joint-b");
    });
}

#[gpui_kit::test]
fn grouped_drafts_settings_focus_and_selection_stay_coherent_at_both_sizes(
    cx: &mut TestAppContext,
) {
    route_selection_joint_case(cx, 880., 540.);
    route_selection_joint_case(cx, 1220., 790.);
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
    let before = cx.update(|cx| app.view.read(cx).notifications.event_count());
    app.click(cx, "overview-replay-tags-replay_of");
    app.wait(cx, |s| {
        s.ins.selected == "replay-child"
            && s.ins.record.is_some()
            && s.notifications.event_count() > before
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
        assert_eq!(s.notifications.event_count(), before + 1);
        assert!(
            s.notifications.entry_len() > 0,
            "expired original must report a recoverable error"
        );
    });
    super::body_ui::assert_ui_isolated(&app.owner);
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
    cx.update(|cx| {
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx)
    });
    if cx.update(|cx| app.view.read(cx).locale()) != crate::Locale::En {
        app.click(cx, "locale");
    }
    assert_eq!(
        cx.update(|cx| app.view.read(cx).locale()),
        crate::Locale::En
    );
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
        assert!(
            w.find("overview-view-failure-details")
                .label()
                .unwrap()
                .contains("SSL")
        );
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
            "ssl-preview-diagnostics-tls_error",
            "ssl-copy-diagnostics-tls_error",
            "ssl-details-diagnostics-tls_error",
        ] {
            assert!(w.find(id).visible(), "{id} missing");
        }
        let field = w.find("ssl-field-diagnostics-tls_error").bounds();
        let preview = w.find("ssl-preview-diagnostics-tls_error").bounds();
        let copy = w.find("ssl-copy-diagnostics-tls_error").bounds();
        let details_control = w.find("ssl-details-diagnostics-tls_error");
        assert!(
            details_control
                .label()
                .unwrap()
                .contains("Local client TLS error")
        );
        let details = details_control.bounds();
        assert!(preview.right() <= copy.left(), "preview overlaps Copy");
        assert!(copy.right() <= details.left(), "Copy overlaps Details");
        assert!(
            details.right() <= field.right(),
            "Details escapes its field"
        );
    })
    .unwrap();
    app.click(cx, "ssl-details-diagnostics-tls_error");
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.has_active_dialog(cx));
        w.press("escape", cx);
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(!w.has_active_dialog(cx));
        assert_eq!(
            w.find("ssl-details-diagnostics-tls_error").focused(),
            Some(true),
            "mouse-opened dialog should return focus to the same visible trigger"
        );
    })
    .unwrap();

    app.click(cx, "original");
    app.wait(cx, |s| {
        s.ins.selected == "original" && s.ins.record.is_some()
    });
    app.click(cx, "SSL");
    app.wait(cx, |s| s.ins.tab == 8);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("ssl-details-diagnostics-tls_error").is_none());
    })
    .unwrap();
    app.click(cx, "failed");
    app.wait(cx, |s| s.ins.selected == "failed" && s.ins.record.is_some());
    app.click(cx, "SSL");
    app.wait(cx, |s| s.ins.tab == 8);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("ssl-details-diagnostics-tls_error").visible());
    })
    .unwrap();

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
        s.ins.selected == "dial-failed"
            && s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id)
                == Some("dial-failed")
    });
    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let action = w.find("overview-view-failure-details");
        assert!(action.visible());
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

#[gpui_kit::test]
fn http_525_and_native_connect_dial_failure_are_distinct_in_detail_tabs(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 880., 540.);
    app.view.update(cx, |s, _| s.ins.tree = false);
    let mut http = fixture_record("http-json-200", "synthetic-http-525-detail");
    let TrafficRecord::Proxy(http_record) = &mut http else {
        unreachable!()
    };
    http_record.request.method = "GET".into();
    http_record.request.uri = "http://ordinary-525.example.test/failure".into();
    http_record.request.host = Some("ordinary-525.example.test".into());
    http_record.request.path = "/failure".into();
    http_record.metadata.connection_id = None;
    http_record.metadata.inspection_mode = None;
    http_record.metadata.tls_enabled = false;
    http_record.metadata.source = proxy::TrafficSource::Proxy;
    http_record.timing.total_duration_ms = Some(37);
    http_record.timing.network = None;
    let http_response = http_record
        .response
        .as_mut()
        .expect("synthetic HTTP response");
    http_response.status_code = 525;
    http_response.status_text = "Synthetic HTTP 525".into();
    http_response.headers.clear();
    http_response.content_type = Some("text/plain".into());
    http_response.body = Some(proxy::BodyRecord::new_text(
        "HTTP-525-ONLY-91D2".into(),
        false,
    ));
    http_response.content_length = Some(18);
    http_response.body_omitted = false;

    let mut connect = fixture_record("connect-passthrough", "synthetic-connect-dial-failure");
    let TrafficRecord::Proxy(connect_record) = &mut connect else {
        unreachable!()
    };
    connect_record.request.method = "CONNECT".into();
    connect_record.request.uri = "https://dial-fail.example.test:443".into();
    connect_record.request.host = Some("dial-fail.example.test".into());
    connect_record.request.path.clear();
    connect_record.metadata.connection_id = None;
    connect_record.metadata.inspection_mode = None;
    connect_record.metadata.tls_enabled = true;
    connect_record.metadata.source = proxy::TrafficSource::Proxy;
    connect_record.timing.total_duration_ms = None;
    connect_record.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
        total: 42_000,
        failure: Some(proxy::timing::Failure::Dial),
        error: Some("synthetic upstream TCP refusal".into()),
        ..Default::default()
    }));
    let connect_response = connect_record
        .response
        .as_mut()
        .expect("synthetic CONNECT response");
    connect_response.status_code = 200;
    connect_response.status_text = "Connection Established".into();
    connect_response.headers.clear();
    connect_response.body = None;
    connect_response.content_length = None;
    connect_response.content_type = None;
    connect_response.body_omitted = false;

    add_record(&app, http);
    add_record(&app, connect);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);

    app.click(cx, "synthetic-http-525-detail");
    app.wait(cx, |s| {
        s.ins.selected == "synthetic-http-525-detail"
            && s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .is_some_and(|record| record.id == "synthetic-http-525-detail")
    });
    app.click(cx, "Request");
    app.wait(cx, |s| {
        s.ins.selected == "synthetic-http-525-detail" && s.ins.tab == 1
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("Request").visible());
    })
    .unwrap();
    app.click(cx, "Response");
    app.wait(cx, |s| {
        s.ins.selected == "synthetic-http-525-detail"
            && s.ins.tab == 2
            && s.ins
                .lines
                .iter()
                .any(|line| line.contains("HTTP-525-ONLY-91D2"))
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("Response").visible());
        assert!(w.find("body-source").visible());
    })
    .unwrap();
    app.click(cx, "Timing");
    app.wait(cx, |s| {
        s.ins.selected == "synthetic-http-525-detail" && s.ins.tab == 3
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("Timing").visible());
    })
    .unwrap();
    cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s
            .ins
            .record
            .as_ref()
            .and_then(|r| r.as_proxy())
            .expect("HTTP record");
        assert_eq!(record.id, "synthetic-http-525-detail");
        assert_eq!(record.request.method, "GET");
        assert_eq!(record.response.as_ref().map(|r| r.status_code), Some(525));
        assert_eq!(record.timing.total_duration_ms, Some(37));
        assert!(record.timing.network.is_none());
    });
    app.click(cx, "Overview");
    app.wait(cx, |s| {
        s.ins.selected == "synthetic-http-525-detail" && s.ins.tab == 0 && s.ins.overview.is_some()
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("overview-field-summary-status").visible());
        assert!(w.find("overview-jump-summary-duration").visible());
    })
    .unwrap();
    cx.update(|cx| {
        let overview = app.view.read(cx).ins.overview.clone().expect("HTTP overview");
        let status = &overview.sections[0].fields[0].value;
        assert!(matches!(status, super::super::overview::Value::Status { class, .. }
            if class.kind == qianlier::model::status::StatusKind::ServerError && class.code == Some(525)));
        assert!(overview.sections[0].fields.iter().any(|field|
            field.id == "duration" && matches!(&field.value, super::super::overview::Value::Jump { text, .. } if text == "37 ms")));
    });

    cx.update_window(app.window, |_, w, cx| {
        app.view.update(cx, |s, cx| {
            s.select_detail("synthetic-connect-dial-failure".into(), w, cx)
        });
    })
    .unwrap();
    app.wait(cx, |s| {
        s.ins.selected == "synthetic-connect-dial-failure"
            && s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .is_some_and(|record| record.id == "synthetic-connect-dial-failure")
    });
    app.click(cx, "Request");
    app.wait(cx, |s| {
        s.ins.selected == "synthetic-connect-dial-failure" && s.ins.tab == 1
    });
    app.click(cx, "Response");
    app.wait(cx, |s| {
        s.ins.selected == "synthetic-connect-dial-failure" && s.ins.tab == 2
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s
            .ins
            .record
            .as_ref()
            .and_then(|r| r.as_proxy())
            .expect("CONNECT record");
        assert_eq!(record.id, "synthetic-connect-dial-failure");
        assert_eq!(record.request.method, "CONNECT");
        assert_eq!(record.response.as_ref().map(|r| r.status_code), Some(200));
        assert!(record.response.as_ref().is_some_and(|r| r.body.is_none()));
        assert!(
            !s.ins
                .lines
                .iter()
                .any(|line| line.contains("HTTP-525-ONLY-91D2"))
        );
    });
    app.click(cx, "Timing");
    app.wait(cx, |s| {
        s.ins.selected == "synthetic-connect-dial-failure" && s.ins.tab == 3
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("Timing").visible());
    })
    .unwrap();
    cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s
            .ins
            .record
            .as_ref()
            .and_then(|r| r.as_proxy())
            .expect("CONNECT record");
        assert_eq!(record.id, "synthetic-connect-dial-failure");
        assert_eq!(record.timing.total_duration_ms, None);
        let network = record
            .timing
            .network
            .as_ref()
            .expect("synthetic dial timing");
        assert_eq!(network.failure, Some(proxy::timing::Failure::Dial));
        assert_eq!(
            network.total, 42_000,
            "synthetic dial setup duration is 42 ms"
        );
    });
    app.click(cx, "Overview");
    app.wait(cx, |s| {
        s.ins.selected == "synthetic-connect-dial-failure"
            && s.ins.tab == 0
            && s.ins.overview.is_some()
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("overview-field-summary-status").visible());
        assert!(w.try_find("overview-jump-summary-duration").is_none());
    })
    .unwrap();
    cx.update(|cx| {
        let overview = app.view.read(cx).ins.overview.clone().expect("CONNECT overview");
        let status = &overview.sections[0].fields[0].value;
        assert!(matches!(status, super::super::overview::Value::Status { class, .. }
            if class.kind == qianlier::model::status::StatusKind::ConnectDialFailed && class.code == Some(200)));
        assert!(overview.alert.as_ref().is_some_and(|alert|
            alert.tone == super::super::overview::AlertTone::Warning));
        assert!(!overview.sections[0].fields.iter().any(|field| field.id == "duration"));
    });
}

#[gpui_kit::test]
fn route_return_reloads_saved_note_and_tags(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let mut record = fixture_record("http-json-200", "saved-metadata-session");
    let TrafficRecord::Proxy(inner) = &mut record else {
        unreachable!()
    };
    inner.metadata.notes = Some("saved note value".into());
    inner.metadata.tags = vec!["saved-tag".into(), "second-tag".into()];
    add_record(&app, record);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);
    app.click(cx, "saved-metadata-session");
    app.wait(cx, |s| s.ins.record.is_some());

    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy
            && s.ins.selected == "saved-metadata-session"
            && s.ins.record.is_some()
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.notes.read(cx).value(), "saved note value");
        assert_eq!(s.tags.read(cx).value(), "saved-tag, second-tag");
    });
}

#[gpui_kit::test]
fn late_a_detail_after_a_b_a_keeps_current_selection_and_annotation_drafts(
    cx: &mut TestAppContext,
) {
    let app = Harness::new(cx);
    let mut a = fixture_record("http-json-200", "late-detail-a");
    if let TrafficRecord::Proxy(record) = &mut a {
        record.metadata.notes = Some("stored a note".into());
        record.metadata.tags = vec!["stored-a".into()];
    }
    let mut b = fixture_record("http-json-200", "late-detail-b");
    if let TrafficRecord::Proxy(record) = &mut b {
        record.metadata.notes = Some("stored b note".into());
        record.metadata.tags = vec!["stored-b".into()];
    }
    add_record(&app, a);
    add_record(&app, b);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);

    let (started, release) = app.defer_next_detail(cx);
    app.click(cx, "late-detail-a");
    let first_request = cx.update(|cx| app.view.read(cx).ins.request);
    assert_eq!(app.wait_for_detail_gate(cx, started), "late-detail-a");

    app.click(cx, "late-detail-b");
    app.wait(cx, |s| {
        s.ins.selected == "late-detail-b"
            && s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id)
                == Some("late-detail-b")
    });
    app.click(cx, "late-detail-a");
    app.wait(cx, |s| {
        s.ins.selected == "late-detail-a"
            && s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id)
                == Some("late-detail-a")
            && s.ins.request != first_request
    });
    cx.update_window(app.window, |_, w, cx| {
        app.view.read(cx).notes.clone().update(cx, |notes, cx| {
            notes.set_value("draft after second A", w, cx);
        });
        app.view.read(cx).tags.clone().update(cx, |tags, cx| {
            tags.set_value("draft-tag-after-second-a", w, cx);
        });
    })
    .unwrap();

    assert!(release.send(()).is_ok());
    app.wait(cx, |s| {
        s.ins
            .detail_callback_observations
            .iter()
            .any(|(request, id, loaded, accepted)| {
                *request == first_request && id == "late-detail-a" && *loaded && !accepted
            })
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, "late-detail-a");
        assert_eq!(
            s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id),
            Some("late-detail-a")
        );
        assert_eq!(s.notes.read(cx).value(), "draft after second A");
        assert_eq!(s.tags.read(cx).value(), "draft-tag-after-second-a");
    });
}

#[gpui_kit::test]
fn same_id_new_dataset_rejects_late_detail_and_preserves_new_drafts(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let mut original = fixture_record("http-json-200", "same-id-detail");
    if let TrafficRecord::Proxy(record) = &mut original {
        record.metadata.notes = Some("old dataset note".into());
        record.metadata.tags = vec!["old-dataset".into()];
    }
    add_record(&app, original);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);
    let original_dataset = cx.update(|cx| app.view.read(cx).ins.dataset);

    let (started, release) = app.defer_next_detail(cx);
    app.click(cx, "same-id-detail");
    let old_request = cx.update(|cx| app.view.read(cx).ins.request);
    assert_eq!(app.wait_for_detail_gate(cx, started), "same-id-detail");

    let mut replacement = fixture_record("http-json-200", "same-id-detail");
    if let TrafficRecord::Proxy(record) = &mut replacement {
        record.metadata.notes = Some("new dataset note".into());
        record.metadata.tags = vec!["new-dataset".into()];
    }
    {
        let mut store = app.owner.state.traffic_store.blocking_lock();
        store.clear().expect("clear test store");
        store.add_traffic_record(replacement);
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| {
        s.ins.dataset != original_dataset && s.ins.rows.len() == 1
    });
    app.click(cx, "same-id-detail");
    app.wait(cx, |s| {
        s.ins.dataset != original_dataset
            && s.ins.selected == "same-id-detail"
            && s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id)
                == Some("same-id-detail")
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.notes.read(cx).value(), "new dataset note");
        assert_eq!(s.tags.read(cx).value(), "new-dataset");
    });
    cx.update_window(app.window, |_, w, cx| {
        app.view.read(cx).notes.clone().update(cx, |notes, cx| {
            notes.set_value("new dataset draft", w, cx);
        });
        app.view.read(cx).tags.clone().update(cx, |tags, cx| {
            tags.set_value("new-dataset-draft", w, cx);
        });
    })
    .unwrap();

    assert!(release.send(()).is_ok());
    app.wait(cx, |s| {
        s.ins
            .detail_callback_observations
            .iter()
            .any(|(request, id, loaded, accepted)| {
                *request == old_request && id == "same-id-detail" && *loaded && !accepted
            })
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_ne!(s.ins.dataset, original_dataset);
        assert_eq!(s.ins.selected, "same-id-detail");
        assert_eq!(
            s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id),
            Some("same-id-detail")
        );
        assert_eq!(s.notes.read(cx).value(), "new dataset draft");
        assert_eq!(s.tags.read(cx).value(), "new-dataset-draft");
    });
}

#[gpui_kit::test]
fn expired_route_return_detail_cannot_clear_new_selection_or_consume_drafts(
    cx: &mut TestAppContext,
) {
    let app = Harness::new(cx);
    let mut original = fixture_record("http-json-200", "expired-route-source");
    if let TrafficRecord::Proxy(record) = &mut original {
        record.metadata.notes = Some("source note".into());
        record.metadata.tags = vec!["source-tag".into()];
    }
    add_record(&app, original);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);
    app.click(cx, "expired-route-source");
    app.wait(cx, |s| {
        s.ins.selected == "expired-route-source" && s.ins.record.is_some()
    });
    cx.update_window(app.window, |_, w, cx| {
        app.view.read(cx).notes.clone().update(cx, |notes, cx| {
            notes.set_value("source route draft", w, cx);
        });
        app.view.read(cx).tags.clone().update(cx, |tags, cx| {
            tags.set_value("source-route-draft", w, cx);
        });
    })
    .unwrap();

    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    let (started, release) = app.defer_next_detail(cx);
    app.click(cx, "Proxy");
    assert_eq!(
        app.wait_for_detail_gate(cx, started),
        "expired-route-source"
    );
    let old_request = cx.update(|cx| app.view.read(cx).ins.request);

    let mut replacement = fixture_record("http-json-200", "new-route-selection");
    if let TrafficRecord::Proxy(record) = &mut replacement {
        record.metadata.notes = Some("replacement note".into());
        record.metadata.tags = vec!["replacement-tag".into()];
    }
    {
        let mut store = app.owner.state.traffic_store.blocking_lock();
        store.clear().expect("clear test store");
        store.add_traffic_record(replacement);
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| {
        s.ins.rows.iter().any(|row| row.id == "new-route-selection")
    });
    app.click(cx, "new-route-selection");
    app.wait(cx, |s| {
        s.ins.selected == "new-route-selection"
            && s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id)
                == Some("new-route-selection")
    });
    cx.update_window(app.window, |_, w, cx| {
        app.view.read(cx).notes.clone().update(cx, |notes, cx| {
            notes.set_value("replacement draft", w, cx);
        });
        app.view.read(cx).tags.clone().update(cx, |tags, cx| {
            tags.set_value("replacement-draft-tag", w, cx);
        });
    })
    .unwrap();

    assert!(release.send(()).is_ok());
    app.wait(cx, |s| {
        s.ins
            .detail_callback_observations
            .iter()
            .any(|(request, id, loaded, accepted)| {
                *request == old_request && id == "expired-route-source" && !loaded && !accepted
            })
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, "new-route-selection");
        assert_eq!(
            s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id),
            Some("new-route-selection")
        );
        assert_eq!(s.notes.read(cx).value(), "replacement draft");
        assert_eq!(s.tags.read(cx).value(), "replacement-draft-tag");
    });
}

#[derive(Clone, Copy, PartialEq)]
enum OriginalRace {
    Editing,
    Reopened,
    Closed,
    Missing,
    ChangedTab,
    ChangedDataset,
    EvictedAfterRead,
    ReinsertedAfterMiss,
}

fn check_late_original(cx: &mut TestAppContext, case: OriginalRace) {
    use OriginalRace::*;
    use std::sync::atomic::Ordering;
    let app = Harness::new(cx);
    cx.update(|cx| app.view.update(cx, |s, _| s.ins.tree = false));
    add_record(&app, fixture_record("http-json-200", "slow-original"));
    let mut child = fixture_record("http-json-200", "editing-child");
    let TrafficRecord::Proxy(inner) = &mut child else {
        unreachable!()
    };
    inner.metadata.replay_of = Some("slow-original".into());
    inner.metadata.source = proxy::TrafficSource::Proxy;
    inner.metadata.client_addr = "replay".into();
    inner.metadata.tags = vec!["replay".into(), "replay-source:slow-original".into()];
    add_record(&app, child);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, "editing-child");
    app.wait(cx, |s| s.ins.record.is_some());
    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    let draft = if matches!(case, EvictedAfterRead | ReinsertedAfterMiss) {
        app.click(cx, "replay");
        let editor = cx.update(|cx| app.view.read(cx).ins.replay.clone().unwrap());
        super::replay_ui::replace(
            &app,
            cx,
            "replay-url",
            "https://draft.example.test/original",
        );
        app.click(cx, "replay-tab-body");
        super::replay_ui::replace(&app, cx, "replay-body", "keep original draft");
        app.click(cx, "replay-cancel");
        Some(editor)
    } else {
        None
    };
    let before = cx.update(|cx| app.view.read(cx).notifications.event_count());
    let gate = Arc::new(crate::PreviousResponseTestGate::default());
    app.view
        .update(cx, |s, _| s.ins.original_gate = Some(gate.clone()));
    app.click(cx, "overview-replay-tags-replay_of");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    if matches!(case, Missing | ReinsertedAfterMiss) {
        assert!(
            app.owner
                .state
                .traffic_store
                .blocking_lock()
                .ui_test_remove_hot_proxy("slow-original")
        );
    }
    let url = "https://preserve.example.test/edited";
    let body = "my unsent child body";
    let editor = if matches!(case, Editing | Reopened | Closed | Missing) {
        app.click(cx, "replay");
        let editor = cx.update(|cx| app.view.read(cx).ins.replay.clone().unwrap());
        super::replay_ui::replace(&app, cx, "replay-url", url);
        app.click(cx, "replay-tab-body");
        super::replay_ui::replace(&app, cx, "replay-body", body);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("replay-url").value(), Some(url));
            assert_eq!(
                editor.read(cx).body_for_test(w, cx),
                (body.to_owned(), true)
            );
        })
        .unwrap();
        Some(editor)
    } else {
        None
    };
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    match case {
        Closed | Reopened => {
            app.click(cx, "replay-cancel");
            if case == Reopened {
                app.click(cx, "replay");
                app.click(cx, "replay-body");
            }
        }
        EvictedAfterRead => {
            assert!(
                app.owner
                    .state
                    .traffic_store
                    .blocking_lock()
                    .ui_test_remove_hot_proxy("slow-original")
            );
        }
        ReinsertedAfterMiss => {
            add_record(&app, fixture_record("http-json-200", "slow-original"));
        }
        ChangedTab => {
            app.click(cx, "Response");
            app.click(cx, "Overview");
        }
        ChangedDataset => {
            app.owner
                .state
                .traffic_store
                .blocking_lock()
                .clear()
                .unwrap();
        }
        _ => {}
    }
    let selected = cx.update(|cx| app.view.read(cx).ins.record.clone().unwrap());
    let focus_before = cx
        .update_window(app.window, |_, w, cx| w.focused(cx))
        .unwrap();
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, "editing-child");
        assert!(Arc::ptr_eq(s.ins.record.as_ref().unwrap(), &selected));
        assert_eq!(s.ins.tab, 0);
        assert_eq!(
            s.notifications.event_count(),
            before + usize::from(case == EvictedAfterRead)
        );
        if let Some(draft) = &draft {
            assert!(s.ins.drafts.get("editing-child") == Some(draft));
            assert_eq!(
                draft.read(cx).body_for_test(w, cx),
                ("keep original draft".to_owned(), false)
            );
            assert!(w.focused(cx) == focus_before);
        } else {
            assert_eq!(s.notifications.event_count(), 0);
        }
        if let Some(editor) = &editor {
            if case == Closed {
                assert!(s.ins.replay.is_none());
                assert!(s.ins.drafts.get("editing-child") == Some(editor));
            } else {
                assert!(s.ins.replay.as_ref() == Some(editor));
                assert_eq!(w.find("replay-url").value(), Some(url));
            }
            assert_eq!(
                editor.read(cx).body_for_test(w, cx),
                (body.to_owned(), case != Closed)
            );
        }
    })
    .unwrap();
    if case == Closed {
        app.click(cx, "replay");
        app.click(cx, "replay-body");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(app.view.read(cx).ins.replay.as_ref() == editor.as_ref());
            assert_eq!(w.find("replay-url").value(), Some(url));
            assert_eq!(
                editor.as_ref().unwrap().read(cx).body_for_test(w, cx),
                (body.to_owned(), true)
            );
        })
        .unwrap();
    }
    if let Some(draft) = draft {
        app.click(cx, "replay");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(app.view.read(cx).ins.replay.as_ref() == Some(&draft));
            assert_eq!(
                w.find("replay-url").value(),
                Some("https://draft.example.test/original")
            );
        })
        .unwrap();
    }
    super::body_ui::assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn original_evicted_after_read_reports_once_and_keeps_child_draft(cx: &mut TestAppContext) {
    check_late_original(cx, OriginalRace::EvictedAfterRead);
}

#[gpui_kit::test]
fn original_reinserted_after_miss_does_not_notify_or_navigate(cx: &mut TestAppContext) {
    check_late_original(cx, OriginalRace::ReinsertedAfterMiss);
}

#[gpui_kit::test]
fn original_success_does_not_discard_child_editor(cx: &mut TestAppContext) {
    check_late_original(cx, OriginalRace::Editing);
}

#[gpui_kit::test]
fn original_miss_does_not_notify_during_child_replay(cx: &mut TestAppContext) {
    check_late_original(cx, OriginalRace::Missing);
}

#[gpui_kit::test]
fn original_success_cannot_replace_reopened_child_editor(cx: &mut TestAppContext) {
    check_late_original(cx, OriginalRace::Reopened);
}

#[gpui_kit::test]
fn original_success_stays_invalid_after_closing_child_editor(cx: &mut TestAppContext) {
    check_late_original(cx, OriginalRace::Closed);
}

#[gpui_kit::test]
fn original_success_stays_invalid_after_overview_tab_roundtrip(cx: &mut TestAppContext) {
    check_late_original(cx, OriginalRace::ChangedTab);
}

#[gpui_kit::test]
fn original_success_stays_invalid_after_clear_before_refresh(cx: &mut TestAppContext) {
    check_late_original(cx, OriginalRace::ChangedDataset);
}

#[gpui_kit::test]
fn delayed_replay_original_cannot_replace_a_to_b_to_a_selection(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    cx.update(|cx| app.view.update(cx, |s, _| s.ins.tree = false));
    let mut original = fixture_record("http-json-200", "delayed-live-original");
    let TrafficRecord::Proxy(inner) = &mut original else {
        unreachable!()
    };
    inner.metadata.notes = Some("live original stored note".into());
    add_record(&app, original);

    let mut middle = fixture_record("http-json-200", "delayed-middle-record");
    let TrafficRecord::Proxy(inner) = &mut middle else {
        unreachable!()
    };
    inner.metadata.notes = Some("middle stored note".into());
    add_record(&app, middle);

    let mut child = fixture_record("http-json-200", "delayed-replay-child");
    let TrafficRecord::Proxy(inner) = &mut child else {
        unreachable!()
    };
    inner.metadata.replay_of = Some("delayed-live-original".into());
    inner.metadata.notes = Some("child stored note".into());
    add_record(&app, child);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 3);
    app.click(cx, "delayed-replay-child");
    app.wait(cx, |s| {
        s.ins.selected == "delayed-replay-child" && s.ins.record.is_some()
    });
    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());

    let store_gate = app
        .runtime
        .block_on(app.owner.state.traffic_store.clone().lock_owned());
    app.click(cx, "overview-replay-tags-replay_of");
    cx.run_until_parked();
    app.click(cx, "delayed-middle-record");
    app.wait(cx, |s| s.ins.selected == "delayed-middle-record");
    app.click(cx, "delayed-replay-child");
    app.wait(cx, |s| s.ins.selected == "delayed-replay-child");
    drop(store_gate);

    app.wait(cx, |s| {
        s.ins.selected == "delayed-replay-child"
            && s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .is_some_and(|record| record.id == "delayed-replay-child")
    });
    app.click(cx, "Timing");
    app.wait(cx, |s| s.ins.tab == 3);
    cx.run_until_parked();
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, "delayed-replay-child");
        assert_eq!(s.ins.tab, 3);
        assert_eq!(s.notes.read(cx).value(), "child stored note");
    });
}

#[gpui_kit::test]
fn ssl_details_keyboard_focus_returns_only_to_the_same_record(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    cx.update(|cx| {
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Light, None, cx)
    });

    let mut trusted = fixture_record("connect-passthrough", "trusted-client-tls");
    let TrafficRecord::Proxy(inner) = &mut trusted else {
        unreachable!()
    };
    inner.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
        failure: Some(proxy::timing::Failure::ClientTls),
        ..Default::default()
    }));
    let trusted_value = format!("trusted local diagnostic {}", "long ".repeat(32));
    inner
        .response
        .as_mut()
        .expect("response")
        .headers
        .insert("X-Qianlier-Tls-Error".into(), vec![trusted_value.clone()]);
    add_record(&app, trusted);

    let mut raw = fixture_record("http-json-200", "ordinary-525");
    let TrafficRecord::Proxy(inner) = &mut raw else {
        unreachable!()
    };
    inner.response.as_mut().expect("response").status_code = 525;
    let raw_value = "unverified server-supplied diagnostic";
    inner
        .response
        .as_mut()
        .expect("response")
        .headers
        .insert("X-Qianlier-Tls-Error".into(), vec![raw_value.into()]);
    add_record(&app, raw);

    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, "trusted-client-tls");
    app.wait(cx, |s| {
        s.ins.selected == "trusted-client-tls" && s.ins.record.is_some()
    });
    app.view.update(cx, |workspace, cx| {
        workspace.ins.tab = 8;
        cx.notify();
    });
    app.wait(cx, |s| s.ins.tab == 8);

    let mut measured = None;
    cx.update_window(app.window, |_, w, cx| {
        let rem = w.rem_size();
        let splitter_target = w.viewport_size().width - rem * (3.375 + 22.);
        app.view.update(cx, |workspace, cx| {
            workspace.ins.sidebar_width = Some(splitter_target);
            cx.notify();
        });
        w.render_frame(cx);
        let detail_width = w.find("ssl-scroll").bounds().size.width;
        measured = Some((rem, detail_width));
        let field = w.find("ssl-field-diagnostics-tls_error").bounds();
        let preview = w.find("ssl-preview-diagnostics-tls_error").bounds();
        let copy = w.find("ssl-copy-diagnostics-tls_error").bounds();
        let details_control = w.find("ssl-details-diagnostics-tls_error");
        assert!(
            details_control
                .label()
                .unwrap()
                .contains("本地客户端 TLS 错误")
        );
        let details = details_control.bounds();
        assert!(preview.right() <= copy.left(), "preview overlaps Copy");
        assert!(copy.right() <= details.left(), "Copy overlaps Details");
        assert!(details.right() <= field.right(), "Details escapes field");
        println!(
            "trusted geometry viewport={:?} rem={rem:?} detail_width={detail_width:?} field={field:?} preview={preview:?} copy={copy:?} details={details:?}",
            w.viewport_size()
        );
        assert!(
            w.find("ssl-copy-diagnostics-tls_error")
                .label()
                .unwrap()
                .contains("trusted local diagnostic")
        );
        assert!(
            w.find("ssl-details-diagnostics-tls_error")
                .label()
                .unwrap()
                .contains("本地客户端 TLS 错误")
        );
    })
    .unwrap();
    app.click(cx, "ssl-copy-diagnostics-tls_error");
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some(trusted_value.as_str()),
        "TestPlatform clipboard should receive the complete local header value"
    );
    let (rem, detail_width) = measured.expect("measured detail column");
    assert!(
        (detail_width - rem * 22.).abs() <= px(1.),
        "production splitter should reach its 22rem detail minimum: rem={rem:?}, width={detail_width:?}"
    );

    let mut tab_reached_details = false;
    for _ in 0..80 {
        cx.update_window(app.window, |_, w, cx| {
            w.press("tab", cx);
            w.render_frame(cx);
            if w.find("ssl-details-diagnostics-tls_error").focused() == Some(true) {
                tab_reached_details = true;
            }
        })
        .unwrap();
        if tab_reached_details {
            break;
        }
        cx.run_until_parked();
    }
    assert!(tab_reached_details, "Tab never focused SSL Details");
    cx.update_window(app.window, |_, w, cx| {
        w.press("enter", cx);
        w.render_frame(cx);
        assert!(w.has_active_dialog(cx));
        w.press("escape", cx);
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(!w.has_active_dialog(cx));
        assert_eq!(
            w.find("ssl-details-diagnostics-tls_error").focused(),
            Some(true),
            "Escape should restore the still-rendered same-record Details trigger"
        );
        w.press("tab", cx);
        w.render_frame(cx);
        assert_ne!(
            w.find("ssl-details-diagnostics-tls_error").focused(),
            Some(true),
            "Tab should continue keyboard navigation after returning from the dialog"
        );
        w.press("shift-tab", cx);
        w.render_frame(cx);
        assert_eq!(
            w.find("ssl-details-diagnostics-tls_error").focused(),
            Some(true),
            "Shift+Tab should move back to Details"
        );
        w.press("enter", cx);
        w.render_frame(cx);
        assert!(w.has_active_dialog(cx));
        w.press("escape", cx);
        w.press("tab", cx);
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(!w.has_active_dialog(cx));
        assert_ne!(
            w.find("ssl-details-diagnostics-tls_error").focused(),
            Some(true),
            "a Tab press during close should win over delayed restoration"
        );
    })
    .unwrap();

    app.click(cx, "ordinary-525");
    app.wait(cx, |s| {
        s.ins.selected == "ordinary-525" && s.ins.record.is_some()
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let copy = w.find("ssl-copy-diagnostics-tls_error");
        assert!(copy.label().unwrap().contains("X-Qianlier-Tls-Error"));
        assert!(
            copy.label()
                .unwrap()
                .contains("unverified server-supplied diagnostic")
        );
        w.click("ssl-copy-diagnostics-tls_error", cx);
        let details = w.find("ssl-details-diagnostics-tls_error");
        assert!(
            details
                .label()
                .unwrap()
                .contains("未经本地验证的响应头原文")
        );
        assert_ne!(
            details.focused(),
            Some(true),
            "selection change must replace the old focus target"
        );
        println!(
            "unverified detail_button={:?} label={:?}",
            details.bounds(),
            details.label()
        );
    })
    .unwrap();
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some(raw_value),
        "TestPlatform clipboard should preserve the complete unverified value"
    );
    app.click(cx, "locale");
    assert_eq!(
        cx.update(|cx| app.view.read(cx).locale()),
        crate::Locale::En
    );
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let details = w.find("ssl-details-diagnostics-tls_error");
        assert!(
            details
                .label()
                .unwrap()
                .contains("Unverified response header")
        );
        assert!(details.label().unwrap().contains("X-Qianlier-Tls-Error"));
        println!("unverified English detail label={:?}", details.label());
    })
    .unwrap();
}

#[gpui_kit::test]
fn narrow_tls_alert_action_stays_readable_and_opens_ssl(cx: &mut TestAppContext) {
    let app = Harness::sized(cx, 880., 540.);
    let mut failed = fixture_record("connect-passthrough", "narrow-tls-failure");
    let TrafficRecord::Proxy(record) = &mut failed else {
        unreachable!()
    };
    record.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
        failure: Some(proxy::timing::Failure::ClientTls),
        ..Default::default()
    }));
    add_record(&app, failed);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1);
    app.click(cx, "narrow-tls-failure");
    app.wait(cx, |s| s.ins.record.is_some());
    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let action = w.find("overview-view-failure-details");
        assert!(action.visible());
        assert!(action.label().unwrap().contains("SSL"));
    })
    .unwrap();
    app.click(cx, "overview-view-failure-details");
    app.wait(cx, |s| s.ins.tab == 8);
}

#[gpui_kit::test]
fn ssl_details_dialog_binds_source_title_and_complete_original_value(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let local_value = format!(
        "local ClientTls evidence: {}",
        "handshake detail ".repeat(20)
    );
    let spoof_value = "peer supplied 525 diagnostic with intact spacing";

    let mut local = fixture_record("connect-passthrough", "dialog-local-client-tls");
    let TrafficRecord::Proxy(inner) = &mut local else {
        unreachable!()
    };
    inner.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
        failure: Some(proxy::timing::Failure::ClientTls),
        ..Default::default()
    }));
    inner
        .response
        .as_mut()
        .expect("fixture response")
        .headers
        .insert("X-Qianlier-Tls-Error".into(), vec![local_value.clone()]);
    add_record(&app, local);

    let mut ordinary = fixture_record("http-json-200", "dialog-ordinary-525");
    let TrafficRecord::Proxy(inner) = &mut ordinary else {
        unreachable!()
    };
    let response = inner.response.as_mut().expect("fixture response");
    response.status_code = 525;
    response
        .headers
        .insert("X-Qianlier-Tls-Error".into(), vec![spoof_value.to_owned()]);
    add_record(&app, ordinary);

    let har = r#"{"log":{"version":"1.2","entries":[{"startedDateTime":"2026-12-30T00:00:00Z","time":1,"request":{"method":"GET","url":"https://origin.example/","httpVersion":"HTTP/1.1","headers":[]},"response":{"status":525,"statusText":"TLS failure","httpVersion":"HTTP/1.1","headers":[{"name":"X-Qianlier-Tls-Error","value":"peer supplied 525 diagnostic with intact spacing"}],"content":{"size":0,"mimeType":"text/plain"}},"timings":{"send":0,"wait":1,"receive":0,"blocked":0,"dns":-1,"connect":-1,"ssl":-1}}]}}"#;
    let mut imported = proxy::har::import_har(har)
        .expect("in-memory HAR parses")
        .into_iter()
        .next()
        .expect("HAR contains one record");
    imported.id = "dialog-imported-har-525".into();
    add_record(&app, TrafficRecord::Proxy(Box::new(imported)));

    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 3);
    for (record_id, title, value) in [
        (
            "dialog-local-client-tls",
            "本地客户端 TLS 错误",
            local_value.as_str(),
        ),
        (
            "dialog-ordinary-525",
            "未经本地验证的响应头原文",
            spoof_value,
        ),
        (
            "dialog-imported-har-525",
            "未经本地验证的响应头原文",
            spoof_value,
        ),
    ] {
        app.click(cx, record_id);
        app.wait(cx, |s| {
            s.ins.selected == record_id && s.ins.record.is_some()
        });
        app.view.update(cx, |workspace, cx| {
            workspace.ins.tab = 8;
            cx.notify();
        });
        app.wait(cx, |s| s.ins.tab == 8);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find("ssl-details-diagnostics-tls_error").visible());
            assert!(w.find("ssl-preview-diagnostics-tls_error").visible());
            assert!(w.find("ssl-copy-diagnostics-tls_error").visible());
        })
        .unwrap();
        app.click(cx, "ssl-details-diagnostics-tls_error");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.has_active_dialog(cx));
        })
        .unwrap();
        cx.update(|cx| {
            let workspace = app.view.read(cx);
            assert_eq!(
                workspace.last_inspected_text.as_ref(),
                Some(&(title.to_owned(), value.to_owned())),
                "exact title and complete text passed to the actual dialog title and read-only textarea bindings"
            );
        });
        cx.update_window(app.window, |_, w, cx| w.press("escape", cx))
            .unwrap();
        cx.executor().advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
        app.click(cx, "ssl-copy-diagnostics-tls_error");
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some(value),
            "the independently clickable Copy control retains the complete value"
        );
    }

    app.click(cx, "locale");
    assert_eq!(
        cx.update(|cx| app.view.read(cx).locale()),
        crate::Locale::En
    );
    app.click(cx, "dialog-ordinary-525");
    app.wait(cx, |s| s.ins.selected == "dialog-ordinary-525");
    app.view.update(cx, |workspace, cx| {
        workspace.ins.tab = 8;
        cx.notify();
    });
    app.wait(cx, |s| s.ins.tab == 8);
    app.click(cx, "ssl-details-diagnostics-tls_error");
    cx.update(|cx| {
        assert_eq!(
            app.view.read(cx).last_inspected_text.as_ref(),
            Some(&("Unverified response header".into(), spoof_value.into()))
        );
    });
}

#[gpui_kit::test]
fn ssl_detail_controls_remain_independent_at_supported_narrow_viewports(cx: &mut TestAppContext) {
    for (width, height, chinese) in [(880., 540., true), (1220., 790., false)] {
        let app = Harness::sized(cx, width, height);
        let mut raw = fixture_record("http-json-200", "split-controls-525");
        let TrafficRecord::Proxy(inner) = &mut raw else {
            unreachable!()
        };
        inner
            .response
            .as_mut()
            .expect("fixture response")
            .status_code = 525;
        let raw_value = "unverified narrow-width value";
        inner
            .response
            .as_mut()
            .expect("fixture response")
            .headers
            .insert("X-Qianlier-Tls-Error".into(), vec![raw_value.into()]);
        add_record(&app, raw);
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        if !chinese {
            app.click(cx, "locale");
            assert_eq!(
                cx.update(|cx| app.view.read(cx).locale()),
                crate::Locale::En
            );
        }
        app.click(cx, "split-controls-525");
        app.wait(cx, |s| s.ins.record.is_some());
        app.view.update(cx, |workspace, cx| {
            workspace.ins.tab = 8;
            cx.notify();
        });
        app.wait(cx, |s| s.ins.tab == 8);
        let mut detail_width = None;
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let rem = w.rem_size();
            let desired_sidebar = w.viewport_size().width - rem * (3.375 + 22.);
            app.view.update(cx, |workspace, cx| {
                workspace.ins.sidebar_width = Some(desired_sidebar);
                cx.notify();
            });
            w.render_frame(cx);
            w.scroll(
                "ssl-scroll",
                gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., -40.)),
                cx,
            );
            w.render_frame(cx);
            let field = w.find("ssl-field-diagnostics-tls_error").bounds();
            let preview_control = w.find("ssl-preview-diagnostics-tls_error");
            let copy_control = w.find("ssl-copy-diagnostics-tls_error");
            let preview = preview_control.bounds();
            let copy = copy_control.bounds();
            let details = w.find("ssl-details-diagnostics-tls_error");
            let details_bounds = details.bounds();
            println!(
                "SSL control geometry {width}x{height}: viewport={:?} field={field:?} preview={preview:?} preview_visible={} copy={copy:?} details={details_bounds:?}",
                w.viewport_size(),
                preview_control.visible()
            );
            assert!(copy.size.width > px(0.), "Copy has no layout width");
            assert!(preview.size.width > px(0.), "preview has no layout width");
            assert!(details.visible());
            assert!(preview.right() <= copy.left(), "preview overlaps Copy");
            assert!(
                copy.right() <= details_bounds.left(),
                "Copy overlaps Details"
            );
            assert!(
                details_bounds.right() <= field.right(),
                "Details escapes field"
            );
            assert!(details.label().unwrap().contains(if chinese {
                "未经本地验证的响应头原文"
            } else {
                "Unverified response header"
            }));
            detail_width = Some((rem, w.find("ssl-scroll").bounds().size.width));
            w.resize(size(px(width + 120.), px(height + 80.)));
            w.render_frame(cx);
            let resized_field = w.find("ssl-field-diagnostics-tls_error").bounds();
            let resized_preview = w.find("ssl-preview-diagnostics-tls_error").bounds();
            let resized_copy = w.find("ssl-copy-diagnostics-tls_error").bounds();
            let resized_details = w.find("ssl-details-diagnostics-tls_error").bounds();
            assert!(resized_preview.right() <= resized_copy.left());
            assert!(resized_copy.right() <= resized_details.left());
            assert!(resized_details.right() <= resized_field.right());
        })
        .unwrap();
        let (rem, actual) = detail_width.expect("measured detail pane");
        assert!(
            (actual - rem * 22.).abs() <= px(1.),
            "detail pane reaches the production 22rem lower bound at {width}×{height}: rem={rem:?}, actual={actual:?}"
        );
        app.click(cx, "ssl-copy-diagnostics-tls_error");
        assert_eq!(
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .as_deref(),
            Some(raw_value)
        );
        app.click(cx, "ssl-details-diagnostics-tls_error");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.has_active_dialog(cx));
            w.press("escape", cx);
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn no_input_settings_roundtrip_and_tab_focus_stay_in_proxy(cx: &mut TestAppContext) {
    let build_variant = option_env!("QIANLIER_STAGE5_VARIANT").unwrap_or("UNMARKED");
    println!("TEST_BUILD variant={build_variant}");
    let app = Harness::new(cx);
    add_record(&app, fixture_record("http-json-200", "no-input-session"));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| {
        s.ins.rows.iter().any(|row| row.id == "no-input-session")
    });
    app.click(cx, "no-input-session");
    app.wait(cx, |s| {
        s.ins.selected == "no-input-session" && s.ins.record.is_some()
    });
    app.click(cx, "Timing");
    app.wait(cx, |s| s.ins.tab == 3);
    let before = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.ins.selected.clone(),
            s.ins.tab,
            s.query.read(cx).value(),
            s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id)
                .map(str::to_owned),
        )
    });

    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    let settings = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let button = w.find("Settings");
        let focused = w.focused(cx).map(|handle| format!("{handle:?}"));
        let route_handle = format!("{:?}", s.menu_focus.active_route);
        let selected = s.ins.selected.clone();
        let query = s.query.read(cx).value();
        println!("snapshot=after_settings_stable_2_frames selected={selected:?} tab={} query={query:?} route={:?} window_focus={focused:?} active_route_handle={route_handle} button={button:?}", s.ins.tab, s.route);
        (focused, route_handle, button.visible(), button.focused() == Some(true))
    }).unwrap();

    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy
            && s.ins.selected == "no-input-session"
            && s.ins.record.is_some()
            && s.ins.tab == 3
    });
    let proxy = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let button = w.find("Proxy");
        let capture = w.find("Capture");
        let focused = w.focused(cx).map(|handle| format!("{handle:?}"));
        let route_handle = format!("{:?}", s.menu_focus.active_route);
        let query = w.find("traffic-query");
        let list = w.find("traffic-list");
        let list_handle = format!("{:?}", s.list_focus);
        let query_handle = format!("{:?}", s.query.read(cx).focus_handle(cx));
        println!("snapshot=after_proxy_stable_2_frames selected={:?} tab={} query_value={:?} detail_id={:?} route={:?} window_focus={focused:?} active_route_handle={route_handle} query_handle={query_handle} list_handle={list_handle} proxy={button:?} capture={capture:?} query={query:?} list={list:?}", s.ins.selected, s.ins.tab, s.query.read(cx).value(), s.ins.record.as_deref().and_then(qianlier::model::traffic::record_id), s.route);
        (focused, route_handle, button.visible(), button.focused() == Some(true), capture.visible())
    }).unwrap();

    let after_tab = cx.update_window(app.window, |_, w, cx| {
        w.press("tab", cx);
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let proxy = w.find("Proxy");
        let capture = w.find("Capture");
        let query = w.find("traffic-query");
        let list = w.find("traffic-list");
        let focused = w.focused(cx).map(|handle| format!("{handle:?}"));
        let toggle_find = w.try_find("toggle-find");
        let focus_catalog = [
            ("find_button", format!("{:?}", s.find_button)),
            ("list", format!("{:?}", s.list_focus)),
            ("query", format!("{:?}", s.query.read(cx).focus_handle(cx))),
            ("route", format!("{:?}", s.menu_focus.active_route)),
            ("menu.sessions", format!("{:?}", s.menu_focus.sessions)),
            ("menu.request", format!("{:?}", s.menu_focus.request)),
            ("menu.format", format!("{:?}", s.menu_focus.format)),
            ("menu.service", format!("{:?}", s.menu_focus.service)),
            ("menu.system_proxy", format!("{:?}", s.menu_focus.system_proxy)),
            ("menu.run", format!("{:?}", s.menu_focus.run)),
            ("menu.capture_run", format!("{:?}", s.menu_focus.capture_run)),
            ("menu.notifications", format!("{:?}", s.menu_focus.notifications)),
            ("menu.clear", format!("{:?}", s.menu_focus.clear)),
            ("menu.cancel", format!("{:?}", s.menu_focus.cancel)),
            ("menu.dialog", format!("{:?}", s.menu_focus.dialog)),
            ("menu.filter", format!("{:?}", s.menu_focus.filter)),
            ("menu.device", format!("{:?}", s.menu_focus.device)),
            ("menu.edit_plan", format!("{:?}", s.menu_focus.edit_plan)),
            ("menu.service_list", format!("{:?}", s.menu_focus.service_list)),
            ("menu.rule", format!("{:?}", s.menu_focus.rule)),
        ];
        let target_snapshots = [
            ("Proxy", w.try_find("Proxy")),
            ("Capture", w.try_find("Capture")),
            ("traffic-query", w.try_find("traffic-query")),
            ("traffic-list", w.try_find("traffic-list")),
            ("system-proxy", w.try_find("system-proxy")),
            ("system-service", w.try_find("system-service")),
            ("run", w.try_find("run")),
            ("capture-run", w.try_find("capture-run")),
            ("notifications", w.try_find("notifications")),
            ("toggle-find", w.try_find("toggle-find")),
        ];
        println!("FOCUS_TARGET_SNAPSHOTS {target_snapshots:?}");
        let owners: Vec<_> = focus_catalog.iter().filter(|(_, handle)| focused.as_ref() == Some(handle)).map(|(name, _)| *name).collect();
        println!("FOCUS_OWNER_MAP phase=first_tab focused={focused:?} matching_handles={owners:?} find_button={:?} toggle_find={toggle_find:?}", s.find_button);
        println!("snapshot=first_tab_stable_2_frames focused={focused:?} route={:?} active_route_handle={:?} list_handle={:?} query_handle={:?} proxy={proxy:?} capture={capture:?} query={query:?} list={list:?}", s.route, s.menu_focus.active_route, s.list_focus, s.query.read(cx).focus_handle(cx));
        (focused, s.route, proxy.focused() == Some(true), capture.visible(), capture.focused() == Some(true))
    }).unwrap();
    let after_shift_tab = cx.update_window(app.window, |_, w, cx| {
        w.press("shift-tab", cx);
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let proxy = w.find("Proxy");
        let capture = w.find("Capture");
        let query = w.find("traffic-query");
        let list = w.find("traffic-list");
        let focused = w.focused(cx).map(|handle| format!("{handle:?}"));
        let toggle_find = w.try_find("toggle-find");
        let focus_catalog = [
            ("find_button", format!("{:?}", s.find_button)),
            ("list", format!("{:?}", s.list_focus)),
            ("query", format!("{:?}", s.query.read(cx).focus_handle(cx))),
            ("route", format!("{:?}", s.menu_focus.active_route)),
            ("menu.sessions", format!("{:?}", s.menu_focus.sessions)),
            ("menu.request", format!("{:?}", s.menu_focus.request)),
            ("menu.format", format!("{:?}", s.menu_focus.format)),
            ("menu.service", format!("{:?}", s.menu_focus.service)),
            ("menu.system_proxy", format!("{:?}", s.menu_focus.system_proxy)),
            ("menu.run", format!("{:?}", s.menu_focus.run)),
            ("menu.capture_run", format!("{:?}", s.menu_focus.capture_run)),
            ("menu.notifications", format!("{:?}", s.menu_focus.notifications)),
            ("menu.clear", format!("{:?}", s.menu_focus.clear)),
            ("menu.cancel", format!("{:?}", s.menu_focus.cancel)),
            ("menu.dialog", format!("{:?}", s.menu_focus.dialog)),
            ("menu.filter", format!("{:?}", s.menu_focus.filter)),
            ("menu.device", format!("{:?}", s.menu_focus.device)),
            ("menu.edit_plan", format!("{:?}", s.menu_focus.edit_plan)),
            ("menu.service_list", format!("{:?}", s.menu_focus.service_list)),
            ("menu.rule", format!("{:?}", s.menu_focus.rule)),
        ];
        let target_snapshots = [
            ("Proxy", w.try_find("Proxy")),
            ("Capture", w.try_find("Capture")),
            ("traffic-query", w.try_find("traffic-query")),
            ("traffic-list", w.try_find("traffic-list")),
            ("system-proxy", w.try_find("system-proxy")),
            ("system-service", w.try_find("system-service")),
            ("run", w.try_find("run")),
            ("capture-run", w.try_find("capture-run")),
            ("notifications", w.try_find("notifications")),
            ("toggle-find", w.try_find("toggle-find")),
        ];
        println!("FOCUS_TARGET_SNAPSHOTS {target_snapshots:?}");
        let owners: Vec<_> = focus_catalog.iter().filter(|(_, handle)| focused.as_ref() == Some(handle)).map(|(name, _)| *name).collect();
        println!("FOCUS_OWNER_MAP phase=shift_tab focused={focused:?} matching_handles={owners:?} find_button={:?} toggle_find={toggle_find:?}", s.find_button);
        println!("snapshot=shift_tab_stable_2_frames focused={focused:?} route={:?} active_route_handle={:?} list_handle={:?} query_handle={:?} proxy={proxy:?} capture={capture:?} query={query:?} list={list:?}", s.route, s.menu_focus.active_route, s.list_focus, s.query.read(cx).focus_handle(cx));
        (focused, s.route, proxy.visible(), proxy.focused() == Some(true), capture.focused() == Some(true))
    }).unwrap();

    cx.update(|cx| {
        let s = app.view.read(cx);
        let record_id = s
            .ins
            .record
            .as_deref()
            .and_then(qianlier::model::traffic::record_id)
            .map(str::to_owned);
        assert_eq!(s.route, Route::Proxy);
        assert_eq!(s.ins.selected, before.0);
        assert_eq!(s.ins.tab, before.1);
        assert_eq!(s.query.read(cx).value(), before.2);
        assert_eq!(record_id, before.3);
    });
    cx.update_window(app.window, |_, w, cx| {
        w.click("traffic-query", cx);
        w.input("no-input-session", cx);
    })
    .unwrap();
    let query_before_repeat = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let query = w.find("traffic-query");
        let query_handle = format!("{:?}", s.query.read(cx).focus_handle(cx));
        let focused = w.focused(cx).map(|handle| format!("{handle:?}"));
        println!("query_before_repeat_click value={:?} handle={query_handle} focused={focused:?} element={query:?}", s.query.read(cx).value());
        (focused, query_handle, query.visible(), query.focused() == Some(true), s.query.read(cx).value())
    }).unwrap();
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy && s.ins.selected == "no-input-session" && s.ins.record.is_some()
    });
    let query_after_repeat = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let query = w.find("traffic-query");
        let proxy_button = w.find("Proxy");
        let query_handle = format!("{:?}", s.query.read(cx).focus_handle(cx));
        let route_handle = format!("{:?}", s.menu_focus.active_route);
        let focused = w.focused(cx).map(|handle| format!("{handle:?}"));
        println!("query_after_repeat_click value={:?} query_handle={query_handle} route_handle={route_handle} focused={focused:?} query={query:?} proxy={proxy_button:?}", s.query.read(cx).value());
        (focused, query_handle, route_handle, query.visible(), query.focused() == Some(true), s.query.read(cx).value())
    }).unwrap();
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.query.read(cx).value(), "no-input-session");
        assert_eq!(s.ins.selected, "no-input-session");
        assert_eq!(s.ins.tab, 3);
    });
    assert!(query_before_repeat.2 && query_before_repeat.3);
    assert!(query_after_repeat.3);
    assert_eq!(query_after_repeat.5, "no-input-session");
    assert!(
        query_after_repeat.0.as_deref() == Some(query_after_repeat.1.as_str())
            || query_after_repeat.0.as_deref() == Some(query_after_repeat.2.as_str()),
        "same-route click leaves focus on the actual query or route handle"
    );
    assert_eq!(
        query_after_repeat.4,
        query_after_repeat.0.as_deref() == Some(query_after_repeat.1.as_str())
    );
    cx.update_window(app.window, |_, w, cx| {
        w.click("traffic-query", cx);
        w.press(
            if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            },
            cx,
        );
        w.press("backspace", cx);
    })
    .unwrap();
    app.wait(cx, |s| s.ins.rows.len() == 1);
    cx.update(|cx| assert!(app.view.read(cx).query.read(cx).value().is_empty()));

    app.click(cx, "network-stats");
    app.wait(cx, |s| s.route == Route::Proxy && s.in_network_tool());
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy && !s.in_network_tool() && s.ins.selected == "no-input-session"
    });
    let tool_return = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let proxy_button = w.find("Proxy");
        let list = w.find("traffic-list");
        let focused = w.focused(cx).map(|handle| format!("{handle:?}"));
        let route_handle = format!("{:?}", s.menu_focus.active_route);
        let list_handle = format!("{:?}", s.list_focus);
        println!("stats_tool_return focused={focused:?} route_handle={route_handle} list_handle={list_handle} route={:?} proxy={proxy_button:?} list={list:?}", s.route);
        (focused, route_handle, list_handle, proxy_button.visible(), proxy_button.focused() == Some(true), list.visible(), s.list_focus.is_focused(w))
    }).unwrap();
    assert!(tool_return.3 && tool_return.5);
    assert!(
        tool_return.0.as_deref() == Some(tool_return.1.as_str())
            || tool_return.0.as_deref() == Some(tool_return.2.as_str()),
        "Stats return focus belongs to visible route or list control"
    );
    assert_eq!(
        tool_return.4,
        tool_return.0.as_deref() == Some(tool_return.1.as_str())
    );
    assert_eq!(
        tool_return.6,
        tool_return.0.as_deref() == Some(tool_return.2.as_str())
    );

    let isolated = app
        .owner
        .state
        .system_proxy
        .lock()
        .expect("lock UI test proxy manager")
        .is_ui_test_isolated();
    let system_refresh = cx.update(|cx| app.view.read(cx).system_refresh_entry_hits);
    println!(
        "PROCESS_GUARD variant={build_variant} isolated={isolated} system_refresh_entries={system_refresh}"
    );
    assert!(
        isolated,
        "the actual per-instance manager must reject host proxy access"
    );
    assert_eq!(
        system_refresh, 4,
        "constructor's fake=None system refresh returns before providers"
    );
    assert!(
        settings.2,
        "Settings route control is visible after the explicit click"
    );
    assert_eq!(
        settings.0.as_deref(),
        Some(settings.1.as_str()),
        "after a real Settings click, the same-window focus must map to the visible Settings route handle"
    );
    assert_eq!(
        settings.3,
        settings.0.as_deref() == Some(settings.1.as_str()),
        "Settings focused indicator matches the same-window active handle"
    );
    assert!(
        proxy.2 && proxy.4,
        "Proxy and Capture controls are visible on return"
    );
    assert_eq!(
        proxy.0.as_deref(),
        Some(proxy.1.as_str()),
        "after a real Proxy return click, the same-window focus must map to the visible Proxy route handle"
    );
    assert_eq!(
        proxy.3,
        proxy.0.as_deref() == Some(proxy.1.as_str()),
        "Proxy focused indicator matches the same-window active handle"
    );
    assert_eq!(
        after_tab.1,
        Route::Proxy,
        "Tab moved focus without activating Capture"
    );
    assert!(
        after_tab.0.is_some() && after_tab.3 && after_tab.4,
        "first Tab targets the visible Capture control without activating its route"
    );
    assert_ne!(
        after_tab.0.as_deref(),
        Some(proxy.1.as_str()),
        "Tab leaves the prior active route handle"
    );
    assert_eq!(
        after_shift_tab.1,
        Route::Proxy,
        "Shift+Tab moved focus without activating a route"
    );
    assert!(
        after_shift_tab.0.is_some() && after_shift_tab.2 && !after_shift_tab.4,
        "Shift+Tab leaves Capture unfocused"
    );
    assert_ne!(
        after_shift_tab.0, after_tab.0,
        "Tab and Shift+Tab reach distinct focus targets"
    );
    drop(app);
    cx.run_until_parked();
}

fn stage5_store_metadata(app: &Harness, id: &str) -> (Option<String>, Vec<String>) {
    let store = app.owner.state.traffic_store.blocking_lock();
    let record = store
        .get_by_id(id)
        .expect("synthetic record remains stored");
    let proxy = record.as_proxy().expect("proxy record");
    (proxy.metadata.notes.clone(), proxy.metadata.tags.clone())
}

fn stage5_assert_process_guard(cx: &mut TestAppContext, app: &Harness, case: &str) {
    let isolated = app
        .owner
        .state
        .system_proxy
        .lock()
        .expect("lock UI test proxy manager")
        .is_ui_test_isolated();
    let refresh = cx.update(|cx| app.view.read(cx).system_refresh_entry_hits);
    println!("PROCESS_GUARD case={case} isolated={isolated} system_refresh_entries={refresh}");
    assert!(
        isolated,
        "the actual per-instance manager must reject host proxy access"
    );
}

#[gpui_kit::test]
fn stage5_no_input_settings_proxy_roundtrip_focus_and_context(cx: &mut TestAppContext) {
    let variant = option_env!("QIANLIER_STAGE5_VARIANT").unwrap_or("UNMARKED");
    println!("TEST_BUILD variant={variant} case=no_input_settings_proxy_roundtrip");
    let app = Harness::new(cx);
    let mut record = fixture_record("http-json-200", "stage5-no-input");
    if let TrafficRecord::Proxy(proxy) = &mut record {
        proxy.metadata.notes = Some("saved-note-a".into());
        proxy.metadata.tags = vec!["saved-tag-a".into()];
    }
    add_record(&app, record);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| {
        s.ins.rows.iter().any(|row| row.id == "stage5-no-input")
    });
    app.click(cx, "stage5-no-input");
    app.wait(cx, |s| {
        s.ins.selected == "stage5-no-input" && s.ins.record.is_some()
    });
    app.click(cx, "Timing");
    app.wait(cx, |s| s.ins.tab == 3);
    let before = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.route,
            s.ins.selected.clone(),
            s.ins.tab,
            s.query.read(cx).value(),
            s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id)
                .map(str::to_owned),
        )
    });
    let store_before = stage5_store_metadata(&app, "stage5-no-input");
    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    let settings = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx); w.render_frame(cx);
        let s = app.view.read(cx); let button = w.find("Settings");
        let focus = w.focused(cx); let route = s.menu_focus.active_route.clone();
        println!("STAGE5_FOCUS case=no_input phase=settings route={:?} focused={focus:?} route_handle={route:?} element={button:?}", s.route);
        (focus, route, button.visible(), button.focused() == Some(true))
    }).unwrap();
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy
            && s.ins.selected == "stage5-no-input"
            && s.ins.record.is_some()
            && s.ins.tab == 3
    });
    let proxy = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx); w.render_frame(cx);
        let s = app.view.read(cx); let button = w.find("Proxy"); let list = w.find("traffic-list");
        let focus = w.focused(cx); let route = s.menu_focus.active_route.clone();
        println!("STAGE5_FOCUS case=no_input phase=proxy_return route={:?} focused={focus:?} route_handle={route:?} element={button:?} list={list:?}", s.route);
        (focus, route, button.visible(), button.focused() == Some(true), s.ins.selected.clone(), s.ins.tab, s.query.read(cx).value(), s.ins.record.as_deref().and_then(qianlier::model::traffic::record_id).map(str::to_owned))
    }).unwrap();
    let store_after = stage5_store_metadata(&app, "stage5-no-input");
    stage5_assert_process_guard(cx, &app, "no_input_settings_proxy_roundtrip");
    assert!(
        settings.2 && proxy.2,
        "both clicked route controls remain visible"
    );
    assert!(
        settings.3 && proxy.3,
        "visible Settings and Proxy buttons themselves report focused"
    );
    assert_eq!(
        settings.0.as_ref(),
        Some(&settings.1),
        "Settings route click leaves same-window focus on visible active route"
    );
    assert_eq!(
        proxy.0.as_ref(),
        Some(&proxy.1),
        "Proxy return leaves same-window focus on visible active route"
    );
    assert_eq!(before.0, Route::Proxy);
    assert_eq!(
        (proxy.4.clone(), proxy.5, proxy.6.clone(), proxy.7.clone()),
        (
            before.1.clone(),
            before.2,
            before.3.clone(),
            before.4.clone()
        )
    );
    assert_eq!(
        store_after, store_before,
        "navigation does not write saved notes or tags"
    );
}

#[gpui_kit::test]
fn stage5_repeated_proxy_click_preserves_typed_query_focus(cx: &mut TestAppContext) {
    let variant = option_env!("QIANLIER_STAGE5_VARIANT").unwrap_or("UNMARKED");
    println!("TEST_BUILD variant={variant} case=repeated_proxy_query");
    let app = Harness::new(cx);
    add_record(&app, fixture_record("http-json-200", "stage5-repeat"));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| {
        s.ins.rows.iter().any(|row| row.id == "stage5-repeat")
    });
    app.click(cx, "stage5-repeat");
    app.wait(cx, |s| s.ins.record.is_some());
    app.click(cx, "Timing");
    app.wait(cx, |s| s.ins.tab == 3);
    cx.update_window(app.window, |_, w, cx| {
        w.click("traffic-query", cx);
        w.input("typed-route-query", cx);
    })
    .unwrap();
    app.wait(cx, |s| s.ins.rows.is_empty() && s.ins.record.is_some());
    let before = cx.update_window(app.window, |_, w, cx| { w.render_frame(cx); w.render_frame(cx); let s=app.view.read(cx); let h=s.query.read(cx).focus_handle(cx); println!("STAGE5_FOCUS case=repeated_proxy phase=before focus={:?} query_handle={h:?} element={:?}", w.focused(cx),w.find("traffic-query")); h }).unwrap();
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy && s.ins.selected == "stage5-repeat" && s.ins.record.is_some()
    });
    let after = cx.update_window(app.window, |_, w, cx| { w.render_frame(cx); w.render_frame(cx); let s=app.view.read(cx); let h=s.query.read(cx).focus_handle(cx); println!("STAGE5_FOCUS case=repeated_proxy phase=after focus={:?} query_handle={h:?} element={:?}",w.focused(cx),w.find("traffic-query")); (w.focused(cx),h,w.find("traffic-query").focused(),s.query.read(cx).value(),s.ins.selected.clone(),s.ins.tab) }).unwrap();
    stage5_assert_process_guard(cx, &app, "repeated_proxy_query");
    assert_eq!(
        after.0.as_ref(),
        Some(&before),
        "same-route click preserves the active query handle"
    );
    assert_eq!(after.1, before);
    assert_eq!(after.2, Some(true));
    assert_eq!(after.3, "typed-route-query");
    assert_eq!(after.4, "stage5-repeat");
    assert_eq!(after.5, 3);
}

#[gpui_kit::test]
fn stage5_stats_return_keeps_visible_session_list_focus(cx: &mut TestAppContext) {
    let variant = option_env!("QIANLIER_STAGE5_VARIANT").unwrap_or("UNMARKED");
    println!("TEST_BUILD variant={variant} case=stats_return_list_focus");
    let app = Harness::new(cx);
    add_record(&app, fixture_record("http-json-200", "stage5-stats"));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| {
        s.ins.rows.iter().any(|row| row.id == "stage5-stats")
    });
    app.click(cx, "stage5-stats");
    app.wait(cx, |s| s.ins.record.is_some());
    app.click(cx, "network-stats");
    app.wait(cx, |s| s.route == Route::Proxy && s.in_network_tool());
    let before = cx.update_window(app.window, |_, w, cx| { w.render_frame(cx); let s=app.view.read(cx); println!("STAGE5_FOCUS case=stats_return phase=panel route={:?} list_focus={:?} focused={:?}",s.route,s.list_focus,w.focused(cx)); s.list_focus.clone() }).unwrap();
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy && !s.in_network_tool() && s.ins.selected == "stage5-stats"
    });
    let after = cx.update_window(app.window, |_,w,cx| { w.render_frame(cx); w.render_frame(cx); let s=app.view.read(cx); let list=w.find("traffic-list"); let focus=w.focused(cx); println!("STAGE5_FOCUS case=stats_return phase=sessions route={:?} focus={focus:?} list_focus={:?} element={list:?}",s.route,s.list_focus); (focus,s.list_focus.clone(),list.visible(),list.focused()) }).unwrap();
    stage5_assert_process_guard(cx, &app, "stats_return_list_focus");
    assert_eq!(
        after.0.as_ref(),
        Some(&before),
        "same-window list focus requested by show_panel remains actual owner"
    );
    assert_eq!(after.1, before);
    assert!(after.2);
    assert_eq!(after.3, Some(true));
}

#[gpui_kit::test]
fn stage5_tab_moves_to_visible_capture_without_activating(cx: &mut TestAppContext) {
    let variant = option_env!("QIANLIER_STAGE5_VARIANT").unwrap_or("UNMARKED");
    println!("TEST_BUILD variant={variant} case=tab_focus_not_activation");
    let app = Harness::new(cx);
    add_record(&app, fixture_record("http-json-200", "stage5-tab"));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == "stage5-tab"));
    app.click(cx, "stage5-tab");
    app.wait(cx, |s| s.ins.record.is_some());
    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy && s.ins.selected == "stage5-tab"
    });
    let before = cx
        .update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            w.render_frame(cx);
            let s = app.view.read(cx);
            println!(
                "STAGE5_FOCUS case=tab phase=before route={:?} focus={:?} proxy={:?}",
                s.route,
                w.focused(cx),
                w.find("Proxy")
            );
            s.ins.selected.clone()
        })
        .unwrap();
    let after_tab = cx.update_window(app.window, |_, w, cx| {
        w.press("tab", cx);
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let focused = w.focused(cx);
        let catalog = [
            ("route", s.menu_focus.active_route.clone()),
            ("list", s.list_focus.clone()),
            ("query", s.query.read(cx).focus_handle(cx)),
            ("service", s.menu_focus.service.clone()),
            ("system_proxy", s.menu_focus.system_proxy.clone()),
            ("run", s.menu_focus.run.clone()),
            ("capture_run", s.menu_focus.capture_run.clone()),
        ];
        let owners: Vec<_> = catalog.iter().filter(|(_, handle)| focused.as_ref() == Some(handle)).map(|(name, _)| *name).collect();
        let proxy = w.find("Proxy");
        let capture = w.find("Capture");
        let query = w.find("traffic-query");
        let list = w.find("traffic-list");
        println!("FOCUS_OWNER_MAP case=tab phase=first_tab focused={focused:?} matching_handles={owners:?}");
        println!("STAGE5_FOCUS case=tab phase=after route={:?} selected={:?} focused={focused:?} owner={owners:?} proxy={proxy:?} capture={capture:?} query={query:?} list={list:?}", s.route, s.ins.selected);
        (focused, s.route, s.ins.selected.clone(), capture.visible(), capture.focused())
    }).unwrap();
    let after_shift = cx.update_window(app.window, |_, w, cx| {
        w.press("shift-tab", cx);
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let focused = w.focused(cx);
        let proxy = w.find("Proxy");
        let capture = w.find("Capture");
        println!("STAGE5_FOCUS case=tab phase=shift_tab route={:?} selected={:?} focused={focused:?} proxy={proxy:?} capture={capture:?}", s.route, s.ins.selected);
        (focused, s.route, s.ins.selected.clone(), proxy.visible(), proxy.focused(), capture.focused())
    }).unwrap();
    stage5_assert_process_guard(cx, &app, "tab_focus_not_activation");
    assert_eq!(
        after_tab.1,
        Route::Proxy,
        "Tab moves focus without activating a route"
    );
    assert_eq!(
        after_tab.2, before,
        "Tab preserves selected synthetic record"
    );
    assert!(after_tab.3, "Capture route button is visible");
    assert_eq!(
        after_tab.4,
        Some(true),
        "Tab should focus visible Capture navigation control without activating it"
    );
    assert_eq!(after_shift.1, Route::Proxy);
    assert_eq!(after_shift.2, before);
    assert!(
        after_shift.3 && after_shift.4 == Some(true),
        "Shift+Tab returns to the visible Proxy route"
    );
    assert_ne!(
        after_shift.0, after_tab.0,
        "Tab and Shift+Tab produce distinct targets"
    );
}

#[gpui_kit::test]
fn stage5_hidden_query_handle_is_not_accepted_as_visible_focus(cx: &mut TestAppContext) {
    let variant = option_env!("QIANLIER_STAGE5_VARIANT").unwrap_or("UNMARKED");
    println!("TEST_BUILD variant={variant} case=hidden_query_lifecycle");
    let app = Harness::new(cx);
    let mut record = fixture_record("http-json-200", "stage5-hidden-query");
    if let TrafficRecord::Proxy(proxy) = &mut record {
        proxy.metadata.notes = Some("saved-hidden-query-note".into());
        proxy.metadata.tags = vec!["saved-hidden-query-tag".into()];
    }
    add_record(&app, record);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| {
        s.ins.rows.iter().any(|row| row.id == "stage5-hidden-query")
    });
    app.click(cx, "stage5-hidden-query");
    app.wait(cx, |s| {
        s.ins.selected == "stage5-hidden-query" && s.ins.record.is_some()
    });
    app.click(cx, "Timing");
    app.wait(cx, |s| s.ins.tab == 3);
    cx.update_window(app.window, |_, w, cx| {
        w.click("traffic-query", cx);
    })
    .unwrap();
    app.wait(cx, |s| s.ins.rows.len() == 1 && s.ins.record.is_some());
    let saved_before = stage5_store_metadata(&app, "stage5-hidden-query");
    let before = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let handle = s.query.read(cx).focus_handle(cx);
        let focused = w.focused(cx);
        let query = w.find("traffic-query");
        println!("LIFECYCLE case=query phase=proxy_before_settings focused={focused:?} query_handle={handle:?} query={query:?} selected={:?} tab={} value={:?}", s.ins.selected, s.ins.tab, s.query.read(cx).value());
        (handle, s.ins.selected.clone(), s.ins.tab, s.query.read(cx).value(), s.ins.record.as_deref().and_then(qianlier::model::traffic::record_id).map(str::to_owned))
    }).unwrap();

    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    let settings = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let settings = w.find("Settings");
        let query_mounted = w.try_find("traffic-query").is_some();
        let focused = w.focused(cx);
        println!("LIFECYCLE case=query phase=settings_stable focused={focused:?} route_handle={:?} settings={settings:?} old_query_handle={:?} query_mounted={query_mounted}", s.menu_focus.active_route, before.0);
        (focused, s.menu_focus.active_route.clone(), settings.visible(), settings.focused(), query_mounted)
    }).unwrap();
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy
            && s.ins.selected == before.1
            && s.ins.record.is_some()
            && s.ins.tab == before.2
    });
    let returned = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let focused = w.focused(cx);
        let route = w.find("Proxy");
        let query = w.find("traffic-query");
        let list = w.find("traffic-list");
        let current_query = s.query.read(cx).focus_handle(cx);
        let current_list = s.list_focus.clone();
        let detail_id = s.ins.record.as_deref().and_then(qianlier::model::traffic::record_id).map(str::to_owned);
        println!("LIFECYCLE case=query phase=proxy_return_stable focused={focused:?} old_query_handle={:?} current_query_handle={current_query:?} list_handle={current_list:?} proxy={route:?} query={query:?} list={list:?} selected={:?} detail_id={detail_id:?} tab={} query_value={:?}", before.0, s.ins.selected, s.ins.tab, s.query.read(cx).value());
        (focused, s.menu_focus.active_route.clone(), current_query, current_list, route.visible(), route.focused(), query.visible(), query.focused(), list.visible(), list.focused(), s.ins.selected.clone(), detail_id, s.ins.tab, s.query.read(cx).value())
    }).unwrap();
    let tab = cx.update_window(app.window, |_, w, cx| {
        w.press("tab", cx);
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let focused = w.focused(cx);
        let capture = w.find("Capture");
        let proxy = w.find("Proxy");
        println!("LIFECYCLE case=query phase=first_tab focused={focused:?} route={:?} selected={:?} capture={capture:?} proxy={proxy:?}", s.route, s.ins.selected);
        (focused, s.route, s.ins.selected.clone(), capture.visible(), capture.focused(), capture.checked(), proxy.visible())
    }).unwrap();
    let shift_tab = cx.update_window(app.window, |_, w, cx| {
        w.press("shift-tab", cx);
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let focused = w.focused(cx);
        let capture = w.find("Capture");
        let proxy = w.find("Proxy");
        println!("LIFECYCLE case=query phase=shift_tab focused={focused:?} route={:?} selected={:?} capture={capture:?} proxy={proxy:?}", s.route, s.ins.selected);
        (focused, s.route, s.ins.selected.clone(), proxy.visible(), proxy.focused(), capture.focused())
    }).unwrap();
    let saved_after = stage5_store_metadata(&app, "stage5-hidden-query");
    stage5_assert_process_guard(cx, &app, "hidden_query_lifecycle");
    assert!(
        settings.2 && settings.3 == Some(true) && !settings.4,
        "Settings is the mounted focused route while Proxy query is unmounted"
    );
    assert!(
        returned.4 && returned.6 && returned.8,
        "Proxy, query, and list are mounted and visible after return"
    );
    let focus_matches_visible =
        (returned.0.as_ref() == Some(&returned.1) && returned.4 && returned.5 == Some(true))
            || (returned.0.as_ref() == Some(&returned.2) && returned.6 && returned.7 == Some(true))
            || (returned.0.as_ref() == Some(&returned.3) && returned.8 && returned.9 == Some(true));
    assert!(
        focus_matches_visible,
        "same-window focus maps to a currently mounted, visible, focused Proxy control"
    );
    assert_eq!(
        (
            returned.10.clone(),
            returned.12,
            returned.13.clone(),
            returned.11.clone()
        ),
        (
            before.1.clone(),
            before.2,
            before.3.clone(),
            before.4.clone()
        )
    );
    assert_eq!(
        saved_after, saved_before,
        "Settings roundtrip does not write stored metadata"
    );
    assert_ne!(
        before.0, settings.1,
        "old query handle and Settings route handle are distinct same-window handles"
    );
    assert_eq!(tab.1, Route::Proxy);
    assert_eq!(tab.2, before.1);
    assert!(
        tab.3 && tab.4 == Some(true),
        "first Tab after remount focuses visible Capture control"
    );
    assert_eq!(tab.5, Some(false), "Tab does not activate Capture");
    assert!(tab.6);
    assert_eq!(shift_tab.1, Route::Proxy);
    assert_eq!(shift_tab.2, before.1);
    assert!(
        shift_tab.3 && shift_tab.4 == Some(true),
        "Shift+Tab returns focus to visible Proxy control"
    );
    assert_eq!(
        shift_tab.5,
        Some(false),
        "Shift+Tab leaves Capture inactive"
    );
}

#[gpui_kit::test]
fn stage5_hidden_list_handle_is_not_accepted_as_visible_focus(cx: &mut TestAppContext) {
    let variant = option_env!("QIANLIER_STAGE5_VARIANT").unwrap_or("UNMARKED");
    println!("TEST_BUILD variant={variant} case=hidden_list_lifecycle");
    let app = Harness::new(cx);
    let mut record = fixture_record("http-json-200", "stage5-hidden-list");
    if let TrafficRecord::Proxy(proxy) = &mut record {
        proxy.metadata.notes = Some("saved-hidden-list-note".into());
        proxy.metadata.tags = vec!["saved-hidden-list-tag".into()];
    }
    add_record(&app, record);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| {
        s.ins.rows.iter().any(|row| row.id == "stage5-hidden-list")
    });
    app.click(cx, "stage5-hidden-list");
    app.wait(cx, |s| {
        s.ins.selected == "stage5-hidden-list" && s.ins.record.is_some()
    });
    let saved_before = stage5_store_metadata(&app, "stage5-hidden-list");
    let before = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let handle = s.list_focus.clone();
        let focused = w.focused(cx);
        let list = w.find("traffic-list");
        println!("LIFECYCLE case=list phase=proxy_before_settings focused={focused:?} list_handle={handle:?} list={list:?} selected={:?} tab={}", s.ins.selected, s.ins.tab);
        (handle, s.ins.selected.clone(), s.ins.tab, s.query.read(cx).value(), s.ins.record.as_deref().and_then(qianlier::model::traffic::record_id).map(str::to_owned))
    }).unwrap();

    app.click(cx, "Settings");
    app.wait(cx, |s| s.route == Route::Settings);
    let settings = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let settings = w.find("Settings");
        let list_mounted = w.try_find("traffic-list").is_some();
        let focused = w.focused(cx);
        println!("LIFECYCLE case=list phase=settings_stable focused={focused:?} route_handle={:?} settings={settings:?} old_list_handle={:?} list_mounted={list_mounted}", s.menu_focus.active_route, before.0);
        (focused, s.menu_focus.active_route.clone(), settings.visible(), settings.focused(), list_mounted)
    }).unwrap();
    app.click(cx, "Proxy");
    app.wait(cx, |s| {
        s.route == Route::Proxy
            && s.ins.selected == before.1
            && s.ins.record.is_some()
            && s.ins.tab == before.2
    });
    let returned = cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        let focused = w.focused(cx);
        let route = w.find("Proxy");
        let query = w.find("traffic-query");
        let list = w.find("traffic-list");
        let current_query = s.query.read(cx).focus_handle(cx);
        let current_list = s.list_focus.clone();
        let detail_id = s.ins.record.as_deref().and_then(qianlier::model::traffic::record_id).map(str::to_owned);
        println!("LIFECYCLE case=list phase=proxy_return_stable focused={focused:?} old_list_handle={:?} current_list_handle={current_list:?} query_handle={current_query:?} proxy={route:?} query={query:?} list={list:?} selected={:?} detail_id={detail_id:?} tab={}", before.0, s.ins.selected, s.ins.tab);
        (focused, s.menu_focus.active_route.clone(), current_query, current_list, route.visible(), route.focused(), query.visible(), query.focused(), list.visible(), list.focused(), s.ins.selected.clone(), detail_id, s.ins.tab, s.query.read(cx).value())
    }).unwrap();
    let saved_after = stage5_store_metadata(&app, "stage5-hidden-list");
    stage5_assert_process_guard(cx, &app, "hidden_list_lifecycle");
    assert!(
        settings.2 && settings.3 == Some(true) && !settings.4,
        "Settings is the mounted focused route while Proxy list is unmounted"
    );
    assert!(
        returned.4 && returned.6 && returned.8,
        "Proxy, query, and list are mounted and visible after return"
    );
    let focus_matches_visible =
        (returned.0.as_ref() == Some(&returned.1) && returned.4 && returned.5 == Some(true))
            || (returned.0.as_ref() == Some(&returned.2) && returned.6 && returned.7 == Some(true))
            || (returned.0.as_ref() == Some(&returned.3) && returned.8 && returned.9 == Some(true));
    assert!(
        focus_matches_visible,
        "same-window focus maps to a currently mounted, visible, focused Proxy control"
    );
    assert_eq!(
        (
            returned.10.clone(),
            returned.12,
            returned.13.clone(),
            returned.11.clone()
        ),
        (before.1, before.2, before.3, before.4)
    );
    assert_eq!(
        saved_after, saved_before,
        "Settings roundtrip does not write stored metadata"
    );
    assert_ne!(
        before.0, settings.1,
        "old list handle and Settings route handle are distinct same-window handles"
    );
}

#[gpui_kit::test]
fn stage5_two_test_windows_keep_route_and_query_focus_independent(cx: &mut TestAppContext) {
    let variant = option_env!("QIANLIER_STAGE5_VARIANT").unwrap_or("UNMARKED");
    println!("TEST_BUILD variant={variant} case=two_test_windows");
    let first = Harness::new(cx);
    let second = Harness::second_window(cx, &first);
    add_record(&first, fixture_record("http-json-200", "stage5-window-one"));
    add_record(
        &second,
        fixture_record("http-json-200", "stage5-window-two"),
    );
    first.dispatch(cx, DesktopCommand::Refresh);
    second.dispatch(cx, DesktopCommand::Refresh);
    first.wait(cx, |s| s.ins.rows.len() == 2);
    second.wait(cx, |s| s.ins.rows.len() == 2);
    first.click(cx, "stage5-window-one");
    first.wait(cx, |s| {
        s.ins.selected == "stage5-window-one" && s.ins.record.is_some()
    });
    second.click(cx, "stage5-window-two");
    second.wait(cx, |s| {
        s.ins.selected == "stage5-window-two" && s.ins.record.is_some()
    });
    cx.update_window(second.window, |_, w, cx| {
        w.click("traffic-query", cx);
        w.input("window-two-query", cx);
    })
    .unwrap();
    second.wait(cx, |s| s.ins.rows.is_empty() && s.ins.record.is_some());
    let second_before = cx.update_window(second.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = second.view.read(cx);
        let handle = s.query.read(cx).focus_handle(cx);
        let focused = w.focused(cx);
        let query = w.find("traffic-query");
        println!("WINDOW_FOCUS phase=second_before_route_click focused={focused:?} query_handle={handle:?} query={query:?} route={:?} selected={:?} value={:?}", s.route, s.ins.selected, s.query.read(cx).value());
        (handle, s.ins.selected.clone(), s.ins.tab, s.query.read(cx).value())
    }).unwrap();
    let first_before = cx
        .update_window(first.window, |_, w, cx| {
            w.render_frame(cx);
            let s = first.view.read(cx);
            println!(
                "WINDOW_FOCUS phase=first_before_route_click focused={:?} route={:?} selected={:?}",
                w.focused(cx),
                s.route,
                s.ins.selected
            );
            (s.route, s.ins.selected.clone())
        })
        .unwrap();

    first.click(cx, "Settings");
    first.wait(cx, |s| s.route == Route::Settings);
    let first_route_state = cx.update(|cx| {
        let s = first.view.read(cx);
        (s.route, s.ins.selected.clone())
    });
    let second_route_state = cx.update(|cx| {
        let s = second.view.read(cx);
        (
            s.route,
            s.ins.selected.clone(),
            s.ins.tab,
            s.query.read(cx).value(),
        )
    });
    let first_focus = cx
        .update_window(first.window, |_, w, cx| {
            w.render_frame(cx);
            w.render_frame(cx);
            (w.focused(cx), w.find("Settings"))
        })
        .unwrap();
    let second_focus = cx
        .update_window(second.window, |_, w, cx| {
            w.render_frame(cx);
            w.render_frame(cx);
            let s = second.view.read(cx);
            (
                w.focused(cx),
                w.find("traffic-query"),
                s.query.read(cx).focus_handle(cx),
            )
        })
        .unwrap();
    println!(
        "WINDOW_FOCUS phase=after_first_settings_click first_route={:?} first_selected={:?} first_focus={:?} first_settings={:?} second_route={:?} second_selected={:?} second_focus={:?} second_query_handle={:?} second_query={:?} second_value={:?}",
        first_route_state.0,
        first_route_state.1,
        first_focus.0,
        first_focus.1,
        second_route_state.0,
        second_route_state.1,
        second_focus.0,
        second_focus.2,
        second_focus.1,
        second_route_state.3
    );
    let first_isolated = first
        .owner
        .state
        .system_proxy
        .lock()
        .expect("lock first test proxy manager")
        .is_ui_test_isolated();
    let second_isolated = second
        .owner
        .state
        .system_proxy
        .lock()
        .expect("lock second test proxy manager")
        .is_ui_test_isolated();
    let refreshes = cx.update(|cx| {
        (
            first.view.read(cx).system_refresh_entry_hits,
            second.view.read(cx).system_refresh_entry_hits,
        )
    });
    println!(
        "PROCESS_GUARD case=two_test_windows isolated={first_isolated}/{second_isolated} system_refresh_entries={refreshes:?}"
    );
    assert!(
        first_isolated && second_isolated,
        "both actual manager instances must reject host proxy access"
    );
    assert!(refreshes.0 > 0 && refreshes.1 > 0);
    assert_eq!(first_before.0, Route::Proxy);
    assert_eq!(first_route_state.0, Route::Settings);
    assert!(first_focus.1.visible());
    assert_eq!(
        first_focus.1.focused(),
        Some(true),
        "the visible Settings button in window one reports focus"
    );
    assert!(
        first_route_state.1.is_empty(),
        "Settings hides and clears only its own session selection"
    );
    assert_eq!(
        second_route_state.0,
        Route::Proxy,
        "window one route click must not change window two route"
    );
    assert_eq!(second_route_state.1, second_before.1);
    assert_eq!(second_route_state.2, second_before.2);
    assert_eq!(second_route_state.3, second_before.3);
    assert_eq!(
        second_focus.0.as_ref(),
        Some(&second_before.0),
        "window two keeps its own actual query focus handle"
    );
    assert!(second_focus.1.visible());
    assert_eq!(second_focus.1.focused(), Some(true));
    assert_ne!(
        second_focus.0, first_focus.0,
        "window focus owners remain distinct"
    );
}

fn run_long_tls_to_dial_case(cx: &mut TestAppContext, width: f32, height: f32, chinese: bool) {
    let app = Harness::sized(cx, width, height);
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
    let mut tls = fixture_record("connect-passthrough", "ui-tls-long-detail");
    let TrafficRecord::Proxy(tls_proxy) = &mut tls else {
        unreachable!()
    };
    tls_proxy.request.uri = "https://client-tls-long.synthetic.invalid:8443/".into();
    tls_proxy.request.host = Some("client-tls-long.synthetic.invalid:8443".into());
    if let Some(response) = tls_proxy.response.as_mut() {
        response.status_code = 525;
        response.headers.insert(
            "X-Qianlier-Tls-Error".into(),
            vec!["synthetic ClientHello rejected; no external connection".into()],
        );
    }
    tls_proxy.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
        failure: Some(proxy::timing::Failure::ClientTls),
        ..Default::default()
    }));
    add_record(&app, tls);
    let mut dial = fixture_record("connect-passthrough", "ui-dial-failure");
    let TrafficRecord::Proxy(dial_proxy) = &mut dial else {
        unreachable!()
    };
    dial_proxy.request.uri = "https://dial-failure.synthetic.invalid:443/".into();
    dial_proxy.request.host = Some("dial-failure.synthetic.invalid:443".into());
    dial_proxy.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
        failure: Some(proxy::timing::Failure::Dial),
        ..Default::default()
    }));
    if let Some(response) = dial_proxy.response.as_mut() {
        response.status_code = 200;
    }
    add_record(&app, dial);
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| {
        s.ins.rows.iter().any(|row| row.id == "ui-tls-long-detail")
            && s.ins.rows.iter().any(|row| row.id == "ui-dial-failure")
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let tls_row = w.find("ui-tls-long-detail");
        assert!(tls_row.visible());
        assert!(tls_row.label().unwrap_or_default().contains("8443"));
        w.click("ui-tls-long-detail", cx);
    })
    .unwrap();
    app.wait(cx, |s| {
        s.ins.selected == "ui-tls-long-detail"
            && s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id)
                == Some("ui-tls-long-detail")
    });
    app.click(cx, "Overview");
    app.wait(cx, |s| s.ins.tab == 0 && s.ins.overview.is_some());
    app.click(cx, "overview-view-failure-details");
    app.wait(cx, |s| s.ins.tab == 8);
    let trigger = "ssl-details-diagnostics-tls_error";
    cx.update_window(app.window, |_, w, cx| {
        for _ in 0..8 {
            w.render_frame(cx);
            if w.find(trigger).visible() {
                break;
            }
            w.scroll(
                "ssl-scroll",
                gpui_kit::ScrollDelta::Lines(gpui_kit::point(0., -8.)),
                cx,
            );
        }
        w.render_frame(cx);
        assert!(
            w.find(trigger).visible(),
            "SSL detail action must become visible through normal scrolling"
        );
    })
    .unwrap();
    app.click(cx, trigger);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.has_active_dialog(cx));
        w.press("escape", cx);
        w.render_frame(cx);
        assert!(!w.has_active_dialog(cx));
        assert_eq!(w.find(trigger).focused(), Some(true));
    })
    .unwrap();
    assert_eq!(
        cx.update(|cx| app.view.read(cx).ins.selected.as_str().to_owned()),
        "ui-tls-long-detail"
    );
    app.click(cx, "ui-dial-failure");
    app.wait(cx, |s| {
        s.ins.selected == "ui-dial-failure"
            && s.ins
                .record
                .as_deref()
                .and_then(qianlier::model::traffic::record_id)
                == Some("ui-dial-failure")
    });
    cx.update(|cx| {
        let record = app
            .view
            .read(cx)
            .ins
            .record
            .clone()
            .expect("dial detail loaded");
        let proxy = record.as_proxy().expect("dial proxy record");
        assert_eq!(
            proxy.response.as_ref().map(|response| response.status_code),
            Some(200)
        );
        assert_eq!(
            qianlier::model::status::ConnectionStage::from_proxy(proxy),
            qianlier::model::status::ConnectionStage::ConnectDialFailed
        );
    });
}

#[gpui_kit::test]
fn long_client_tls_escape_then_dial_880x540_chinese(cx: &mut TestAppContext) {
    run_long_tls_to_dial_case(cx, 880., 540., true);
}

#[gpui_kit::test]
fn long_client_tls_escape_then_dial_1220x790_english(cx: &mut TestAppContext) {
    run_long_tls_to_dial_case(cx, 1220., 790., false);
}
