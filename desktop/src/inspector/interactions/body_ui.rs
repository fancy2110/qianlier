use super::*;

fn history_records() -> (proxy::TrafficRecord, proxy::TrafficRecord) {
    let mut old = proxy::mock::create_mock_traffic_records().remove(0);
    old.id = "history-200".into();
    old.metadata.source = proxy::TrafficSource::Proxy;
    old.metadata.connection_id = Some("conn-history".into());
    old.metadata.replay_of = None;
    let size = old
        .response
        .as_ref()
        .and_then(|response| response.body.as_ref())
        .map(|body| body.size as u64)
        .expect("fixture body");
    let response = old.response.as_mut().expect("fixture response");
    response
        .headers
        .insert("etag".into(), vec!["\"v3\"".into()]);
    response.content_length = Some(size);
    let start = 1_700_000_000_000;
    old.timing.start_time = start;
    old.timing.end_time = Some(start + 54);
    old.timing.total_duration_ms = Some(54);

    let new_id = "history-304";
    let mut current = old.clone();
    current.id = new_id.into();
    current
        .request
        .headers
        .insert("if-none-match".into(), vec!["\"v3\"".into()]);
    let response = current.response.as_mut().expect("fixture response");
    response.status_code = 304;
    response.status_text = "Not Modified".into();
    response.headers.clear();
    response
        .headers
        .insert("etag".into(), vec!["\"v3\"".into()]);
    response.body = None;
    response.content_type = None;
    response.content_length = None;
    response.body_omitted = false;
    let start = old.timing.end_time.expect("fixture end") + 1_000;
    current.timing.start_time = start;
    current.timing.end_time = Some(start + 40);
    current.timing.total_duration_ms = Some(40);

    (old, current)
}

fn body_text_contains(body: &proxy::BodyRecord, needle: &str) -> bool {
    matches!(&body.content, proxy::BodyContent::Text(text) if text.contains(needle))
}

fn open_cold_link(cx: &mut TestAppContext, directory: &std::path::Path, corrupt: bool) -> Harness {
    let app = Harness::new(cx);
    let (old, current) = history_records();
    let mut store = qianlier::model::traffic::TrafficStore::new_in(directory, false, true);
    store.ui_test_seed_cold(&old).unwrap();
    if corrupt {
        store.ui_test_break_cold_detail(&old.id, false).unwrap();
    }
    store.add_traffic_record(TrafficRecord::Proxy(Box::new(current.clone())));
    *app.owner.state.traffic_store.blocking_lock() = store;
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, current.id.clone());
    app.wait(cx, |s| {
        s.ins.selected == current.id && s.ins.history_report.is_some_and(|r| r.initial.cold == 1)
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(
            s.ins.history_report.unwrap().initial.failed,
            usize::from(corrupt)
        );
        assert_eq!(s.ins.formatted.previous.is_some(), !corrupt);
    });
    app
}

fn repaired_history_retry(
    app: &Harness,
    cx: &mut TestAppContext,
) -> Arc<crate::PreviousResponseTestGate> {
    use std::sync::atomic::Ordering;
    let gate = Arc::new(crate::PreviousResponseTestGate::default());
    app.view
        .update(cx, |s, _| s.ins.initial_history_gate = Some(gate.clone()));
    let old = history_records().0;
    app.owner
        .state
        .traffic_store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(old)));
    app.click(cx, "retry-history");
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    let sequence = cx.update(|cx| app.view.read(cx).ins.history_sequence);
    app.click(cx, "retry-history");
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.history_sequence, sequence);
        assert_eq!(s.ins.history_retry, Some(sequence));
    });
    gate
}

#[gpui_kit::test]
fn cold_error_retries_in_place_only_on_response_and_keeps_focus(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let directory = tempfile::tempdir().unwrap();
    let app = open_cold_link(cx, directory.path(), true);
    app.click(cx, "Request");
    app.wait(cx, |s| s.ins.tab == 1 && !s.ins.navigation.loading);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("history-scope").is_none());
        assert!(w.try_find("retry-history").is_none());
        assert!(w.try_find("previous-response").is_none());
    })
    .unwrap();
    app.choose(cx, "request-more", "标签");
    super::replay_ui::replace(&app, cx, "edit-tags", "pending-tag");
    cx.update(|cx| assert_eq!(app.view.read(cx).tags.read(cx).value(), "pending-tag"));
    app.click(cx, "Response");
    app.wait(cx, |s| {
        s.ins.history_report.is_some_and(|r| r.initial.failed == 1)
    });
    let before = cx.update(|cx| app.view.read(cx).ins.selection_epoch);
    let gate = repaired_history_retry(&app, cx);
    let focus = cx.update(|cx| app.view.read(cx).ins.history_focus.clone().unwrap());
    cx.update_window(app.window, |_, w, cx| w.focus(&focus, cx))
        .unwrap();
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, "history-304");
        assert_eq!(s.ins.selection_epoch, before);
        assert_eq!(s.ins.formatted.previous.as_deref(), Some("history-200"));
        assert_eq!(s.ins.history_report.unwrap().initial.hot, 1);
        assert_eq!(s.ins.history_report.unwrap().initial.cold, 0);
        assert!(w.try_find("retry-history").is_none());
        assert!(focus.is_focused(w));
        assert_eq!(
            w.find("history-target-id").label(),
            Some("#history-200 · 200")
        );
        let evidence = w.find("history-match-evidence");
        let label = evidence.label().unwrap();
        assert!(label.contains("ETag") && !label.contains("v3") && !label.contains("://"));
        assert_eq!(s.tags.read(cx).value(), "pending-tag");
    })
    .unwrap();
    app.click(cx, "previous-response");
    app.wait(cx, |s| {
        s.ins.selected == "history-200" && !s.ins.navigation.loading
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let ids = w.find("history-return-ids");
        let label = ids.label().unwrap();
        assert!(label.contains("#history-304 · 304") && label.contains("#history-200 · 200"));
        assert!(w.find("history-evidence").label().unwrap().contains("ETag"));
        let report = app.view.read(cx).ins.history_report.unwrap();
        assert_eq!(report.recheck.hot, 1);
        assert_eq!(report.recheck.checked, 1);
    })
    .unwrap();
    app.click(cx, "return-304");
    app.wait(cx, |s| {
        s.ins.selected == "history-304" && s.ins.formatted.previous.is_some()
    });
    app.choose(cx, "request-more", "标签");
    cx.update(|cx| assert_eq!(app.view.read(cx).tags.read(cx).value(), "pending-tag"));
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn retry_finishing_during_replay_keeps_failed_lookup_and_editor(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let directory = tempfile::tempdir().unwrap();
    let app = open_cold_link(cx, directory.path(), true);
    let gate = repaired_history_retry(&app, cx);
    app.click(cx, "replay");
    let editor = cx.update(|cx| app.view.read(cx).ins.replay.clone().unwrap());
    let url = "https://draft.example.test/retry";
    let body = "unsent after retry";
    super::replay_ui::replace(&app, cx, "replay-url", url);
    app.click(cx, "replay-tab-body");
    super::replay_ui::replace(&app, cx, "replay-body", body);
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, "history-304");
        assert!(s.ins.replay.as_ref() == Some(&editor));
        assert_eq!(w.find("replay-url").value(), Some(url));
        assert_eq!(
            editor.read(cx).body_for_test(w, cx),
            (body.to_owned(), true)
        );
        assert_eq!(s.ins.history_report.unwrap().initial.failed, 1);
        assert!(s.ins.formatted.previous.is_none());
    })
    .unwrap();
    app.click(cx, "replay-cancel");
    app.click(cx, "retry-history");
    app.wait(cx, |s| s.ins.formatted.previous.is_some());
    cx.update(|cx| assert!(app.view.read(cx).ins.drafts.get("history-304") == Some(&editor)));
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn cold_click_error_and_stale_retry_do_not_replace_304(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let directory = tempfile::tempdir().unwrap();
    let app = open_cold_link(cx, directory.path(), false);
    let store = &app.owner.state.traffic_store;
    store
        .blocking_lock()
        .ui_test_break_cold_detail("history-200", false)
        .unwrap();
    app.click(cx, "previous-response");
    app.wait(cx, |s| s.ins.formatted.previous.is_none());
    cx.update(|cx| {
        let s = app.view.read(cx);
        let report = s.ins.history_report.unwrap();
        assert_eq!(report.initial.checked, 1);
        assert_eq!(report.recheck.cold, 1);
        assert_eq!(report.recheck.checked, 0);
        assert_eq!(report.recheck.failed, 1);
        assert_eq!(s.ins.selected, "history-304");
    });
    let gate = repaired_history_retry(&app, cx);
    store
        .blocking_lock()
        .update_notes("history-200", "changed while reading".into())
        .unwrap();
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, "history-304");
        assert!(s.ins.history_report.unwrap().changed);
        assert!(s.ins.formatted.previous.is_none());
    });
    app.click(cx, "retry-history");
    app.wait(cx, |s| s.ins.formatted.previous.is_some());
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn disabling_spill_after_initial_history_read_rejects_cold_link(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let app = open_cold_link(cx, dir.path(), false);
    app.click(cx, "Request");
    app.wait(cx, |s| s.ins.tab == 1 && !s.ins.navigation.loading);
    let gate = Arc::new(crate::PreviousResponseTestGate::default());
    app.view
        .update(cx, |s, _| s.ins.initial_history_gate = Some(gate.clone()));
    app.click(cx, "Response");
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    let selected = cx.update(|cx| app.view.read(cx).ins.record.clone().unwrap());
    // Inject the settings mutation under the real store lock, after matching.
    app.owner
        .state
        .traffic_store
        .blocking_lock()
        .set_body_spill(false);
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let s = app.view.read(cx);
        let report = s.ins.history_report.unwrap();
        assert_eq!((report.initial.cold, report.initial.checked), (1, 1));
        assert!(report.changed && !report.origin_expired && report.retryable());
        assert!(s.ins.formatted.previous.is_none());
        assert!(w.try_find("previous-response").is_none());
        assert!(w.find("retry-history").visible());
        assert_eq!(s.ins.selected, "history-304");
        assert!(Arc::ptr_eq(s.ins.record.as_ref().unwrap(), &selected));
        assert!(s.ins.current_304.as_ref().unwrap().guard().is_some());
    })
    .unwrap();
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn disabling_spill_after_click_read_keeps_hot_304_through_recheck(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let app = open_cold_link(cx, dir.path(), false);
    let gate = Arc::new(crate::PreviousResponseTestGate::default());
    let selected = app.view.update(cx, |s, _| {
        s.previous_response_test_gate = Some(gate.clone());
        assert_eq!(s.ins.formatted.previous.as_deref(), Some("history-200"));
        s.ins.record.clone().unwrap()
    });
    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    app.owner
        .state
        .traffic_store
        .blocking_lock()
        .set_body_spill(false);
    finish_history_reread(&app, cx, &gate);
    cx.update(|cx| {
        let s = app.view.read(cx);
        let counts = s.ins.history_report.unwrap().recheck;
        assert_eq!((counts.cold, counts.checked, counts.missing), (1, 1, 1));
        assert_eq!(s.ins.selected, "history-304");
        assert!(Arc::ptr_eq(s.ins.record.as_ref().unwrap(), &selected));
        assert!(s.ins.current_304.as_ref().unwrap().guard().is_some());
        assert!(s.ins.formatted.previous.is_none());
        assert!(s.ins.back_to_304.is_none());
    });
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn return_304_icon_restores_304_detail(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let (old, current) = history_records();
    let old_id = old.id.clone();
    let current_id = current.id.clone();
    let store = &app.owner.state.traffic_store;
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(old)));
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(current)));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, current_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == current_id
            && s.ins.record.is_some()
            && s.ins.formatted.previous.as_deref() == Some(old_id.as_str())
    });
    app.click(cx, "previous-response");
    app.wait(cx, |s| {
        s.ins.selected == old_id
            && s.ins.record.is_some()
            && s.ins.back_to_304.as_ref().map(|origin| origin.id.as_str())
                == Some(current_id.as_str())
            && s.ins.formatted.previous.is_none()
    });
    assert_ui_isolated(&app.owner);

    let label = cx.update(|cx| app.view.read(cx).locale().text("Back to 304", "返回 304"));
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let back = w.find("return-304");
        assert!(back.visible());
        assert_eq!(back.label(), Some(label));
        assert_eq!(back.bounds().size.width, px(32.));
        assert_eq!(back.bounds().size.height, px(32.));
        w.hover("return-304", cx);
    })
    .unwrap();
    app.click(cx, "return-304");
    app.wait(cx, |s| {
        s.ins.selected == current_id && s.ins.record.is_some() && s.ins.back_to_304.is_none()
    });
}

#[gpui_kit::test]
fn cold_verified_history_opens_and_returns_to_current_304(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let app = Harness::new(cx);
    let (mut valid, mut current) = history_records();
    valid.id = "history-cold-verified".into();
    let matching_app = proxy::SourceApp {
        name: Some("recorded-client".into()),
        ..proxy::SourceApp::default()
    };
    valid.metadata.source_app = Some(matching_app.clone());
    current.metadata.source_app = Some(matching_app.clone());

    let mut store = qianlier::model::traffic::TrafficStore::new_in(directory.path(), false, true);
    // Four same-target records conflict on source app; the final one is exact.
    for index in 0..4 {
        let mut rejected = valid.clone();
        rejected.id = format!("history-cold-rejected-{index}");
        rejected.metadata.source_app = Some(proxy::SourceApp {
            name: Some(format!("different-client-{index}")),
            ..proxy::SourceApp::default()
        });
        store.ui_test_seed_cold(&rejected).unwrap();
    }
    store.ui_test_seed_cold(&valid).unwrap();
    store.add_traffic_record(TrafficRecord::Proxy(Box::new(current.clone())));
    assert_eq!(store.cold_summaries().len(), 5);
    *app.owner.state.traffic_store.blocking_lock() = store;

    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 6);
    app.click(cx, current.id.clone());
    app.wait(cx, |s| {
        s.ins.selected == current.id && s.ins.history_report.is_some_and(|r| r.initial.checked == 1)
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        let report = s.ins.history_report.unwrap();
        assert_eq!(report.initial.hot, 0);
        assert_eq!(report.initial.cold, 1);
        assert_eq!(report.initial.checked, 1);
        assert!(!report.more);
        assert_eq!(s.ins.formatted.previous.as_deref(), Some(valid.id.as_str()));
    });

    app.click(cx, "previous-response");
    app.wait(cx, |s| {
        s.ins.selected == valid.id
            && s.ins
                .back_to_304
                .as_ref()
                .is_some_and(|origin| origin.id == current.id)
            && !s.ins.navigation.loading
    });
    app.click(cx, "return-304");
    app.wait(cx, |s| {
        s.ins.selected == current.id
            && s.ins.back_to_304.is_none()
            && s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .is_some_and(|record| {
                    record.id == current.id
                        && record
                            .response
                            .as_ref()
                            .is_some_and(|response| response.status_code == 304)
                })
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.tab, 2);
        assert!(
            s.ins
                .current_304
                .as_ref()
                .is_some_and(|source| source.id == current.id)
        );
    });
    assert_ui_isolated(&app.owner);
}

fn open_history_200(
    cx: &mut TestAppContext,
    old: proxy::TrafficRecord,
    current: &proxy::TrafficRecord,
    instance: Option<proxy::RecordInstance>,
    cold_origin: Option<&std::path::Path>,
) -> Harness {
    let app = Harness::new(cx);
    let old_id = old.id.clone();
    {
        let mut store = app.owner.state.traffic_store.blocking_lock();
        if let Some(dir) = cold_origin {
            *store = qianlier::model::traffic::TrafficStore::new_in(dir, false, true);
            store.ui_test_seed_cold(current).unwrap();
        }
        store.add_traffic_record(TrafficRecord::Proxy(Box::new(old)));
        if cold_origin.is_none() {
            let epoch = store.publication_epoch();
            store.add_publication(qianlier::model::traffic::TrafficPublication::tracked(
                TrafficRecord::Proxy(Box::new(current.clone())),
                instance,
                &epoch,
            ));
        }
        assert_eq!(store.proxy_instance(&current.id), instance);
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, current.id.clone());
    app.wait(cx, |s| s.ins.formatted.previous.as_ref() == Some(&old_id));
    app.click(cx, "previous-response");
    app.wait(cx, |s| {
        s.ins.selected == old_id
            && !s.ins.navigation.loading
            && s.ins
                .back_to_304
                .as_ref()
                .is_some_and(|origin| origin.id == current.id && origin.instance == instance)
    });
    app
}

#[gpui_kit::test]
fn empty_decoded_history_keeps_return_to_original_304(cx: &mut TestAppContext) {
    let (mut old, current) = history_records();
    let encoded = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default())
        .finish()
        .unwrap();
    assert!(!encoded.is_empty());
    let response = old.response.as_mut().unwrap();
    response.headers.clear();
    response
        .headers
        .insert("etag".into(), vec!["\"v3\"".into()]);
    response
        .headers
        .insert("content-encoding".into(), vec!["gzip".into()]);
    response.content_type = Some("text/plain".into());
    response.content_length = Some(encoded.len() as u64);
    response.body = Some(proxy::BodyRecord::new_binary(encoded, false));
    response.body_omitted = false;
    let instance = Some(proxy::TrafficStorage::new_record_instance().unwrap());
    let app = open_history_200(cx, old, &current, instance, None);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        w.render_frame(cx);
        let s = app.view.read(cx);
        assert_eq!(
            s.ins.formatted.notice.map(|(_, description)| description),
            Some(s.t("Empty decoded body", "解压后正文为空"))
        );
        assert!(w.find("return-304").visible());
    })
    .unwrap();
    app.click(cx, "return-304");
    app.wait(cx, |s| {
        s.ins.selected == current.id
            && s.ins.back_to_304.is_none()
            && s.ins.annotation_instance == instance
            && s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .and_then(|r| r.response.as_ref())
                .is_some_and(|r| r.status_code == 304)
    });
    assert_ui_isolated(&app.owner);
}

#[derive(Clone, Copy, PartialEq)]
enum ReturnRace {
    Missing,
    WrongStatus,
    NewInstance,
    ReusedId,
    RevisedAfterRead,
    ClearedAfterRead,
    SpillDisabledAfterRead,
    ReplayAfterRead,
}

fn check_return_preserves_history(cx: &mut TestAppContext, case: ReturnRace) {
    use ReturnRace::*;
    use std::sync::atomic::Ordering;

    let (old, mut current) = history_records();
    let old_id = old.id.clone();
    let instance =
        (case == NewInstance).then(|| proxy::TrafficStorage::new_record_instance().unwrap());
    let dir = (case == SpillDisabledAfterRead).then(|| tempfile::tempdir().unwrap());
    let app = open_history_200(cx, old, &current, instance, dir.as_ref().map(|d| d.path()));
    for (title, tab, value) in [("备注", 7, "unsaved note"), ("标签", 6, "unsaved-tag")] {
        app.choose(cx, "request-more", title);
        app.wait(cx, |s| s.ins.tab == tab);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let s = app.view.read(cx);
            let id = if tab == 7 {
                ElementId::from(("input", s.notes.entity_id()))
            } else {
                ElementId::from("edit-tags")
            };
            assert!(w.find(id.clone()).visible());
            w.click(id.clone(), cx);
            w.press("secondary-a", cx);
            w.input(value, cx);
            assert_eq!(w.find(id).value(), Some(value));
        })
        .unwrap();
    }
    app.click(cx, "Response");
    app.wait(cx, |s| s.ins.tab == 2 && !s.ins.navigation.loading);
    app.click(cx, "replay");
    let editor = cx.update(|cx| app.view.read(cx).ins.replay.clone().unwrap());
    let url = "https://draft.example.test/history";
    let body = "unsent 200 draft";
    super::replay_ui::replace(&app, cx, "replay-url", url);
    app.click(cx, "replay-tab-body");
    super::replay_ui::replace(&app, cx, "replay-body", body);
    app.click(cx, "replay-cancel");
    let (displayed, request, epoch) = cx.update(|cx| {
        let s = app.view.read(cx);
        assert!(s.ins.drafts.get(&old_id) == Some(&editor));
        (
            s.ins.record.clone().unwrap(),
            s.ins.request,
            s.ins.selection_epoch,
        )
    });
    let (started, release) = app.defer_next_detail(cx);
    let gate = Arc::new(crate::PreviousResponseTestGate::default());
    app.view.update(cx, |s, _| {
        s.previous_response_test_gate = Some(gate.clone())
    });
    app.click(cx, "return-304");
    assert_eq!(app.wait_for_detail_gate(cx, started), current.id);
    cx.update(|cx| assert_eq!(app.view.read(cx).ins.selected, old_id));

    // Synthetic reuse is a Store injection, not an action exposed by the UI.
    let store = &app.owner.state.traffic_store;
    match case {
        Missing => assert!(store.blocking_lock().ui_test_remove_hot_proxy(&current.id)),
        WrongStatus => {
            current.response.as_mut().unwrap().status_code = 200;
            store
                .blocking_lock()
                .add_traffic_record(TrafficRecord::Proxy(Box::new(current.clone())));
        }
        NewInstance => {
            let replacement = Some(proxy::TrafficStorage::new_record_instance().unwrap());
            let mut store = store.blocking_lock();
            let epoch = store.publication_epoch();
            store.add_publication(qianlier::model::traffic::TrafficPublication::tracked(
                TrafficRecord::Proxy(Box::new(current.clone())),
                replacement,
                &epoch,
            ));
            assert_ne!(instance, replacement);
            assert_eq!(store.proxy_instance(&current.id), replacement);
        }
        ReusedId => {
            // Identical untracked content is not proof of the original publication.
            store
                .blocking_lock()
                .add_traffic_record(TrafficRecord::Proxy(Box::new(current.clone())));
        }
        _ => {}
    }
    release.send(()).unwrap();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    match case {
        RevisedAfterRead => {
            current.request.path = "/other".into();
            store
                .blocking_lock()
                .add_traffic_record(TrafficRecord::Proxy(Box::new(current.clone())));
        }
        ClearedAfterRead => {
            let mut store = store.blocking_lock();
            store.clear().unwrap();
            store.add_traffic_record(TrafficRecord::Proxy(Box::new(current.clone())));
        }
        SpillDisabledAfterRead => {
            let mut store = store.blocking_lock();
            assert!(store.contains_proxy(&current.id));
            store.set_body_spill(false);
            assert!(!store.contains_proxy(&current.id));
            assert!(store.contains_proxy(&old_id));
        }
        ReplayAfterRead => {
            app.click(cx, "replay");
            app.click(cx, "replay-body");
        }
        _ => {}
    }
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, old_id);
        assert_eq!((s.ins.request, s.ins.selection_epoch), (request, epoch));
        assert!(Arc::ptr_eq(s.ins.record.as_ref().unwrap(), &displayed));
        assert_eq!(s.ins.back_to_304.as_ref().unwrap().id, current.id);
        assert_eq!(s.notes.read(cx).value(), "unsaved note");
        assert_eq!(s.tags.read(cx).value(), "unsaved-tag");
        assert_eq!(
            editor.read(cx).body_for_test(w, cx),
            (body.to_owned(), case == ReplayAfterRead)
        );
        if case == ReplayAfterRead {
            assert!(s.ins.replay.as_ref() == Some(&editor));
            assert_eq!(w.find("replay-url").value(), Some(url));
        } else {
            assert!(s.ins.drafts.get(&old_id) == Some(&editor));
        }
        assert_eq!(
            s.notifications.event_count(),
            usize::from(matches!(
                case,
                Missing | WrongStatus | NewInstance | ReusedId
            ))
        );
    })
    .unwrap();
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn missing_original_304_keeps_history_and_drafts(cx: &mut TestAppContext) {
    check_return_preserves_history(cx, ReturnRace::Missing);
}

#[gpui_kit::test]
fn injected_non_304_cannot_replace_original_on_return(cx: &mut TestAppContext) {
    check_return_preserves_history(cx, ReturnRace::WrongStatus);
}

#[gpui_kit::test]
fn injected_new_instance_cannot_replace_original_304_on_return(cx: &mut TestAppContext) {
    check_return_preserves_history(cx, ReturnRace::NewInstance);
}

#[gpui_kit::test]
fn injected_identical_untracked_304_cannot_replace_original_on_return(cx: &mut TestAppContext) {
    check_return_preserves_history(cx, ReturnRace::ReusedId);
}

#[gpui_kit::test]
fn untracked_304_replaced_after_return_read_is_rejected(cx: &mut TestAppContext) {
    check_return_preserves_history(cx, ReturnRace::RevisedAfterRead);
}

#[gpui_kit::test]
fn clear_after_return_read_invalidates_304_before_refresh(cx: &mut TestAppContext) {
    check_return_preserves_history(cx, ReturnRace::ClearedAfterRead);
}

#[gpui_kit::test]
fn disabling_spill_after_return_read_keeps_hot_200_and_drafts(cx: &mut TestAppContext) {
    check_return_preserves_history(cx, ReturnRace::SpillDisabledAfterRead);
}

#[gpui_kit::test]
fn return_304_cannot_discard_reopened_history_replay(cx: &mut TestAppContext) {
    check_return_preserves_history(cx, ReturnRace::ReplayAfterRead);
}

#[gpui_kit::test]
fn return_draft_icon_restores_notes_tab_and_keeps_draft(cx: &mut TestAppContext) {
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
    app.click(cx, id);
    app.wait(cx, |s| s.ins.record.is_some());
    app.choose(cx, "request-more", "备注");
    app.wait(cx, |s| s.ins.tab == 7);
    cx.update_window(app.window, |_, w, cx| {
        app.view
            .read(cx)
            .notes
            .clone()
            .update(cx, |n, cx| n.set_value("draft", w, cx));
    })
    .unwrap();
    app.click(cx, "Response");
    app.wait(cx, |s| s.ins.tab == 2);
    app.view.update(cx, |s, cx| {
        s.ins.selected_ix = None;
        cx.notify();
    });
    cx.update_window(app.window, |_, w, cx| w.render_frame(cx))
        .unwrap();

    let label = cx.update(|cx| {
        app.view
            .read(cx)
            .locale()
            .text("Return to draft", "返回草稿")
    });
    cx.update_window(app.window, |_, w, cx| {
        let back = w.find("return-draft");
        assert!(back.visible());
        assert_eq!(back.label(), Some(label));
        assert_eq!(back.bounds().size.width, px(32.));
        assert_eq!(back.bounds().size.height, px(32.));
        w.hover("return-draft", cx);
    })
    .unwrap();
    app.click(cx, "return-draft");
    app.wait(cx, |s| s.ins.tab == 7 && s.ins.selected_ix == Some(0));
    cx.update(|cx| {
        assert_eq!(app.view.read(cx).notes.read(cx).value().as_ref(), "draft");
    });
}

#[gpui_kit::test]
fn expired_304_hint_is_rendered_and_intersects_viewport(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let (old, current) = history_records();
    let old_id = old.id.clone();
    let current_id = current.id.clone();
    let store = &app.owner.state.traffic_store;
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(old)));
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(current)));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, current_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == current_id && s.ins.formatted.previous.as_deref() == Some(old_id.as_str())
    });
    let generation = store.blocking_lock().generation();
    assert!(store.blocking_lock().ui_test_remove_hot_proxy(&old_id));
    assert_eq!(store.blocking_lock().generation(), generation);
    app.click(cx, "previous-response");
    app.wait(cx, |s| s.ins.formatted.previous.is_none());
    assert_ui_isolated(&app.owner);

    let (selected, detail_id, detail_status, tab, previous, notice, expected_hint) = cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s.ins.record.as_ref().and_then(|r| r.as_proxy());
        (
            s.ins.selected.clone(),
            record.map(|r| r.id.clone()),
            record.and_then(|r| r.response.as_ref().map(|r| r.status_code)),
            s.ins.tab,
            s.ins.formatted.previous.clone(),
            s.ins.formatted.notice.is_some(),
            s.t(
                "No verified earlier response. Disable browser caching and reload to capture the body.",
                "未找到可确认的历史响应。可禁用浏览器缓存后重新加载，以采集正文。",
            ),
        )
    });
    println!(
        "expired-hint prerequisites selected={selected} detail={detail_id:?} status={detail_status:?} tab={tab} previous={previous:?} notice={notice}"
    );
    assert_eq!(selected, current_id);
    assert_eq!(detail_id.as_deref(), Some(current_id.as_str()));
    assert_eq!(detail_status, Some(304));
    assert_eq!(tab, 2);
    assert!(previous.is_none());
    assert!(notice);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let registered = w.try_find("previous-response-recovery-hint").is_some();
        println!("expired-hint completed-frame=true registered={registered}");
        assert!(
            registered,
            "conditional recovery hint absent after verified 304 frame"
        );
        assert_recovery_hint_in_clipped_detail(w, expected_hint, "expired-hint");
    })
    .unwrap();
}

#[gpui_kit::test]
fn late_previous_response_cannot_replace_completed_new_selection(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;

    let app = Harness::new(cx);
    let (old, current) = history_records();
    let old_id = old.id.clone();
    let current_id = current.id.clone();
    let mut alternate = old.clone();
    alternate.id = "history-late-new-selection".into();
    alternate.request.uri = "http://late-selection.test/other".into();
    alternate.request.host = Some("late-selection.test".into());
    alternate.request.path = "/other".into();
    let alternate_id = alternate.id.clone();
    let store = &app.owner.state.traffic_store;
    for record in [old, current, alternate] {
        store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 3);
    app.click(cx, current_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == current_id && s.ins.formatted.previous.as_deref() == Some(old_id.as_str())
    });

    let gate = Arc::new(crate::PreviousResponseTestGate::default());
    app.view.update(cx, |s, _| {
        s.previous_response_test_gate = Some(gate.clone())
    });
    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    println!(
        "late-selection stage=loader-paused; selected={}",
        cx.update(|cx| app.view.read(cx).ins.selected.clone())
    );
    app.click(cx, alternate_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == alternate_id
            && s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .is_some_and(|r| r.id == alternate_id)
    });
    assert_ui_isolated(&app.owner);
    let feedback_before_release = cx.update(|cx| app.view.read(cx).notifications.event_count());

    gate.release.notify_one();
    println!(
        "late-selection stage=loader-released; callback_ran={}; selected={}",
        gate.callback_ran.load(Ordering::SeqCst),
        cx.update(|cx| app.view.read(cx).ins.selected.clone())
    );
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    assert_ui_isolated(&app.owner);
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, alternate_id);
        assert_eq!(
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .map(|r| r.id.as_str()),
            Some(alternate_id.as_str())
        );
        assert!(s.ins.back_to_304.is_none());
        assert_eq!(s.notifications.event_count(), feedback_before_release);
    });
}

pub(super) fn assert_ui_isolated(owner: &Backend) {
    let context = owner.fixture_context().expect("UI backend fixture context");
    let (boundaries, constructed) = context.counts();
    let device_io = context.device_io_counts();
    let listener_binds = owner.listener_bind_hits();
    println!(
        "ui_constructor={constructed}; blocked={boundaries:?}; device_io={device_io:?}; listener_binds={listener_binds}"
    );
    assert_eq!(constructed, 1);
    assert_eq!(boundaries, [0; 10]);
    assert_eq!(device_io, [0; 3]);
    assert_eq!(listener_binds, 0);
}

fn assert_recovery_hint_in_clipped_detail(w: &gpui_kit::Window, expected_label: &str, stage: &str) {
    let hint = w.find("previous-response-recovery-hint");
    let scroll_panel = w.find("response-detail-scroll");
    let detail_pane = w.find("response-detail-pane");
    let hint_id = gpui_kit::ElementId::from("previous-response-recovery-hint");
    let painted: Vec<_> = gpui_kit::base::test_support::texts(w)
        .into_iter()
        .filter(|text| text.text() == expected_label && text.path().contains(&hint_id))
        .collect();
    let viewport = gpui_kit::Bounds {
        origin: gpui_kit::point(px(0.), px(0.)),
        size: w.viewport_size(),
    };
    let hint_bounds = hint.bounds();
    let scroll_bounds = scroll_panel.bounds();
    let pane_bounds = detail_pane.bounds();
    let clipped_top = pane_bounds
        .top()
        .max(scroll_bounds.top())
        .max(viewport.top());
    let clipped_bottom = pane_bounds
        .bottom()
        .min(scroll_bounds.bottom())
        .min(viewport.bottom());
    let clipped_left = pane_bounds
        .left()
        .max(scroll_bounds.left())
        .max(viewport.left());
    let clipped_right = pane_bounds
        .right()
        .min(scroll_bounds.right())
        .min(viewport.right());
    println!(
        "{stage} hint={hint_bounds:?} scroll_panel={scroll_bounds:?} pane={pane_bounds:?} viewport={viewport:?} effective_intersection=({clipped_left},{clipped_top})-({clipped_right},{clipped_bottom}) painted_matches={} painted_bounds={:?} hint_visible={} painted_visible={:?}",
        painted.len(),
        painted.first().map(|text| text.bounds()),
        hint.visible(),
        painted.first().map(|text| text.visible())
    );
    assert!(detail_pane.visible());
    assert!(scroll_panel.visible());
    assert!(hint.visible());
    assert_eq!(hint.label(), Some(expected_label));
    assert_eq!(
        painted.len(),
        1,
        "hint must be observed as actual painted text"
    );
    assert!(
        painted[0].visible(),
        "painted recovery text is clipped by an ancestor"
    );
    let painted_bounds = painted[0].bounds();
    assert!(hint_bounds.left() >= clipped_left && hint_bounds.right() <= clipped_right);
    assert!(hint_bounds.top() >= clipped_top && hint_bounds.bottom() <= clipped_bottom);
    assert!(painted_bounds.left() >= clipped_left && painted_bounds.right() <= clipped_right);
    assert!(painted_bounds.top() >= clipped_top && painted_bounds.bottom() <= clipped_bottom);
}

#[gpui_kit::test]
fn filtered_expired_304_hint_keeps_current_projection_and_position(cx: &mut TestAppContext) {
    let app = Harness::new(cx);
    let (mut old, mut current) = history_records();
    let old_id = old.id.clone();
    let current_id = current.id.clone();
    for record in [&mut old, &mut current] {
        record.request.uri = "http://cache-filter.test/resource".into();
        record.request.host = Some("cache-filter.test".into());
        record.request.path = "/resource".into();
    }
    let mut unrelated = old.clone();
    unrelated.id = "outside-filter".into();
    unrelated.request.uri = "http://unrelated.test/elsewhere".into();
    unrelated.request.host = Some("unrelated.test".into());
    unrelated.request.path = "/elsewhere".into();
    let store = &app.owner.state.traffic_store;
    for record in [old, current, unrelated] {
        store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 3);
    cx.update_window(app.window, |_, w, cx| {
        w.click("traffic-query", cx);
        w.input("cache-filter.test", cx);
    })
    .unwrap();
    app.wait(cx, |s| s.ins.rows.len() == 2);
    let active_filter = cx.update(|cx| app.view.read(cx).query.read(cx).value().to_string());
    assert_eq!(active_filter, "cache-filter.test");
    app.click(cx, current_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == current_id && s.ins.formatted.previous.as_deref() == Some(old_id.as_str())
    });
    let before = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.query.read(cx).value().to_string(),
            s.ins
                .rows
                .iter()
                .map(|row| row.id.clone())
                .collect::<Vec<_>>(),
            s.ins.selected_ix,
        )
    });
    assert_eq!(before.0, "cache-filter.test");
    assert_eq!(before.1.len(), 2);
    assert_eq!(before.1.get(before.2.unwrap()), Some(&current_id));
    let generation = store.blocking_lock().generation();
    assert!(store.blocking_lock().ui_test_remove_hot_proxy(&old_id));
    assert_eq!(store.blocking_lock().generation(), generation);
    app.click(cx, "previous-response");
    app.wait(cx, |s| s.ins.formatted.previous.is_none());
    assert_ui_isolated(&app.owner);

    let after = cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s.ins.record.as_ref().and_then(|r| r.as_proxy());
        (
            s.ins.selected.clone(),
            record.map(|r| r.id.clone()),
            record.and_then(|r| r.response.as_ref().map(|r| r.status_code)),
            s.ins.tab,
            s.ins.formatted.previous.clone(),
            s.query.read(cx).value().to_string(),
            s.ins.rows.iter().map(|row| row.id.clone()).collect::<Vec<_>>(),
            s.ins.selected_ix,
            s.ins.back_to_304.as_ref().map(|origin| origin.id.clone()),
            s.ins.formatted.notice.is_some(),
            s.t(
                "No verified earlier response. Disable browser caching and reload to capture the body.",
                "未找到可确认的历史响应。可禁用浏览器缓存后重新加载，以采集正文。",
            ),
        )
    });
    println!(
        "filtered-expired-hint prerequisites selected={} detail={:?} status={:?} tab={} previous={:?} notice={}",
        after.0, after.1, after.2, after.3, after.4, after.9
    );
    assert_eq!(after.0, current_id);
    assert_eq!(after.1.as_deref(), Some(current_id.as_str()));
    assert_eq!(after.2, Some(304));
    assert_eq!(after.3, 2);
    assert!(after.4.is_none());
    assert_eq!(after.5, before.0);
    assert_eq!(after.6, before.1);
    assert_eq!(after.7, before.2);
    assert!(after.8.is_none());
    assert!(after.9);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let registered = w.try_find("previous-response-recovery-hint").is_some();
        println!("filtered-expired-hint completed-frame=true registered={registered}");
        assert!(
            registered,
            "conditional recovery hint absent after verified filtered 304 frame"
        );
        assert_recovery_hint_in_clipped_detail(w, after.10, "filtered-expired-hint");
    })
    .unwrap();
}

#[gpui_kit::test]
fn stale_previous_callback_cannot_overwrite_same_id_new_dataset(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;

    let app = Harness::new(cx);
    let (mut old, current) = history_records();
    let old_id = old.id.clone();
    let current_id = current.id.clone();
    let stale_marker = "stale-dataset-marker";
    let response = old.response.as_mut().expect("fixture response");
    response.body = Some(proxy::BodyRecord::new_text(stale_marker.into(), false));
    response.content_length = Some(stale_marker.len() as u64);
    let store = &app.owner.state.traffic_store;
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(old)));
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(current)));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, current_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == current_id && s.ins.formatted.previous.as_deref() == Some(old_id.as_str())
    });

    let gate = Arc::new(crate::PreviousResponseTestGate::default());
    app.view.update(cx, |s, _| {
        s.previous_response_test_gate = Some(gate.clone())
    });
    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));

    let replacement_marker = "replacement-dataset-marker";
    store.blocking_lock().clear().expect("clear test store");
    let mut replacement = proxy::mock::create_mock_traffic_records().remove(0);
    replacement.id = old_id.clone();
    replacement.request.uri = "http://replacement.test/new-dataset".into();
    replacement.request.host = Some("replacement.test".into());
    replacement.request.path = "/new-dataset".into();
    let response = replacement.response.as_mut().expect("replacement response");
    response.body = Some(proxy::BodyRecord::new_text(
        replacement_marker.into(),
        false,
    ));
    response.body_omitted = false;
    response.content_length = Some(replacement_marker.len() as u64);
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(replacement)));
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1 && s.ins.selected.is_empty());
    app.click(cx, old_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == old_id
            && s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .is_some_and(|r| {
                    r.id == old_id
                        && r.response
                            .as_ref()
                            .and_then(|response| response.body.as_ref())
                            .is_some_and(|body| body_text_contains(body, replacement_marker))
                })
            && s.ins
                .lines
                .iter()
                .any(|line| line.contains(replacement_marker))
    });
    assert_ui_isolated(&app.owner);
    let feedback_before_release = cx.update(|cx| app.view.read(cx).notifications.event_count());

    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    assert_ui_isolated(&app.owner);
    cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s.ins.record.as_ref().and_then(|r| r.as_proxy()).unwrap();
        let body = record
            .response
            .as_ref()
            .and_then(|response| response.body.as_ref())
            .unwrap();
        assert_eq!(s.ins.selected, old_id);
        assert_eq!(record.id, old_id);
        assert!(body_text_contains(body, replacement_marker));
        assert!(!body_text_contains(body, stale_marker));
        assert!(
            s.ins
                .lines
                .iter()
                .any(|line| line.contains(replacement_marker))
        );
        assert!(!s.ins.lines.iter().any(|line| line.contains(stale_marker)));
        assert!(s.ins.back_to_304.is_none());
        assert_eq!(s.notifications.event_count(), feedback_before_release);
    });
}

fn previous_response_barrier_case(
    cx: &mut TestAppContext,
    old_marker: &str,
) -> (
    Harness,
    String,
    String,
    std::sync::Arc<crate::PreviousResponseTestGate>,
    std::sync::Arc<tokio::sync::Mutex<qianlier::model::traffic::TrafficStore>>,
) {
    let app = Harness::new(cx);
    let (mut old, current) = history_records();
    let old_id = old.id.clone();
    let current_id = current.id.clone();
    let response = old.response.as_mut().expect("fixture response");
    response.body = Some(proxy::BodyRecord::new_text(old_marker.into(), false));
    response.body_omitted = false;
    response.content_length = Some(old_marker.len() as u64);
    let store = app.owner.state.traffic_store.clone();
    for record in [old, current] {
        store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, current_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == current_id && s.ins.formatted.previous.as_deref() == Some(old_id.as_str())
    });
    let gate = std::sync::Arc::new(crate::PreviousResponseTestGate::default());
    app.view.update(cx, |s, _| {
        s.previous_response_test_gate = Some(gate.clone())
    });
    (app, old_id, current_id, gate, store)
}

fn finish_history_reread(
    app: &Harness,
    cx: &mut TestAppContext,
    first: &Arc<crate::PreviousResponseTestGate>,
) {
    use std::sync::atomic::Ordering;
    let next = Arc::new(crate::PreviousResponseTestGate::default());
    app.view.update(cx, |s, _| {
        s.previous_response_test_gate = Some(next.clone())
    });
    first.completion_read_release.notify_one();
    app.wait(cx, |_| first.callback_completed.load(Ordering::SeqCst));
    app.wait(cx, |_| next.started.load(Ordering::SeqCst));
    next.release.notify_one();
    app.wait(cx, |_| next.completion_read_started.load(Ordering::SeqCst));
    next.completion_read_release.notify_one();
    app.wait(cx, |_| next.callback_completed.load(Ordering::SeqCst));
}

#[gpui_kit::test]
fn repeated_revision_changes_stop_after_one_recheck(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let (app, old, current, first, store) = previous_response_barrier_case(cx, "bounded");
    app.click(cx, "previous-response");
    app.wait(cx, |_| first.started.load(Ordering::SeqCst));
    first.release.notify_one();
    app.wait(cx, |_| first.completion_read_started.load(Ordering::SeqCst));
    store
        .blocking_lock()
        .update_notes(&old, "change one".into())
        .unwrap();
    let second = Arc::new(crate::PreviousResponseTestGate::default());
    app.view.update(cx, |s, _| {
        s.previous_response_test_gate = Some(second.clone())
    });
    first.completion_read_release.notify_one();
    app.wait(cx, |_| first.callback_completed.load(Ordering::SeqCst));
    app.wait(cx, |_| second.started.load(Ordering::SeqCst));
    second.release.notify_one();
    app.wait(cx, |_| {
        second.completion_read_started.load(Ordering::SeqCst)
    });
    store
        .blocking_lock()
        .update_notes(&old, "change two".into())
        .unwrap();
    let third = Arc::new(crate::PreviousResponseTestGate::default());
    app.view.update(cx, |s, _| {
        s.previous_response_test_gate = Some(third.clone())
    });
    second.completion_read_release.notify_one();
    app.wait(cx, |_| second.callback_completed.load(Ordering::SeqCst));
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, current);
        assert!(s.ins.history_changed);
        assert!(!third.started.load(Ordering::SeqCst));
        assert!(s.previous_response_test_gate.is_some());
    });
    app.click(cx, "previous-response");
    app.wait(cx, |_| third.started.load(Ordering::SeqCst));
    third.release.notify_one();
    app.wait(cx, |_| third.completion_read_started.load(Ordering::SeqCst));
    third.completion_read_release.notify_one();
    app.wait(cx, |_| third.callback_completed.load(Ordering::SeqCst));
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, old);
        assert_eq!(s.notes.read(cx).value(), "change two");
    });
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn locale_changes_during_replay_defer_one_304_lookup(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let (app, old, current, _, _) = previous_response_barrier_case(cx, "locale");
    let before = cx.update(|cx| app.view.read(cx).ins.request);
    let gate = Arc::new(crate::PreviousResponseTestGate::default());
    app.view.update(cx, |s, _| {
        s.ins.initial_history_gate = Some(gate.clone());
        s.previous_response_test_gate = None;
    });
    app.click(cx, "replay");
    app.click(cx, "locale");
    app.click(cx, "locale");
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.request, before);
        assert_eq!(s.ins.formatted.previous.as_ref(), Some(&old));
        assert!(s.ins.deferred_304_format);
        assert!(s.ins.initial_history_gate.is_some());
    });
    app.click(cx, "replay-cancel");
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.request, before + 1);
        assert_eq!(s.ins.selected, current);
        assert_eq!(s.ins.formatted.previous.as_ref(), Some(&old));
        assert!(!s.ins.deferred_304_format);
    });
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn tag_receipt_during_replay_refreshes_304_only_on_exit(cx: &mut TestAppContext) {
    use super::super::annotation_drafts::{Field, ReceiptPause};
    let (app, old, current, _, _) = previous_response_barrier_case(cx, "receipt");
    let pause = ReceiptPause::default();
    app.view.update(cx, |s, _| {
        s.previous_response_test_gate = None;
        s.ins.annotation_receipt_pauses.insert(
            (
                s.ins.dataset,
                current.clone(),
                s.ins.annotation_instance,
                Field::Tags,
            ),
            pause.clone(),
        );
    });
    app.choose(cx, "request-more", "标签");
    super::replay_ui::replace(&app, cx, "edit-tags", "receipt-tag");
    app.click(cx, "save");
    app.wait(cx, |_| pause.reached());
    app.click(cx, "Response");
    app.click(cx, "replay");
    let editor = cx.update(|cx| app.view.read(cx).ins.replay.clone().unwrap());
    let request = cx.update(|cx| app.view.read(cx).ins.request);
    pause.release();
    app.wait(cx, |s| s.ins.deferred_304_format);
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert!(s.ins.replay.as_ref() == Some(&editor));
        assert_eq!(s.ins.request, request);
        assert_eq!(
            s.ins
                .record
                .as_ref()
                .unwrap()
                .as_proxy()
                .unwrap()
                .metadata
                .tags,
            ["receipt-tag"]
        );
    });
    app.click(cx, "replay-cancel");
    app.wait(cx, |s| s.ins.formatted.previous.as_ref() == Some(&old));
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.request, request + 1);
        assert_eq!(s.ins.selected, current);
        assert_eq!(s.tags.read(cx).value(), "receipt-tag");
        assert!(s.ins.drafts.get(&current) == Some(&editor));
    });
    assert_ui_isolated(&app.owner);
}

fn reversed_annotation_receipts(cx: &mut TestAppContext, edit_again: bool) {
    use super::super::annotation_drafts::{Field, ReceiptPause};
    use std::sync::atomic::Ordering;
    let (app, old, current, _, store) = previous_response_barrier_case(cx, "two receipts");
    let tags = ReceiptPause::default();
    let notes = ReceiptPause::default();
    let (dataset, instance) = app.view.update(cx, |s, _| {
        s.previous_response_test_gate = None;
        for (field, pause) in [(Field::Tags, &tags), (Field::Notes, &notes)] {
            s.ins.annotation_receipt_pauses.insert(
                (
                    s.ins.dataset,
                    current.clone(),
                    s.ins.annotation_instance,
                    field,
                ),
                pause.clone(),
            );
        }
        (s.ins.dataset, s.ins.annotation_instance)
    });
    app.choose(cx, "request-more", "标签");
    super::replay_ui::replace(&app, cx, "edit-tags", "stored-tag");
    cx.update(|cx| assert_eq!(app.view.read(cx).tags.read(cx).value(), "stored-tag"));
    app.click(cx, "save");
    app.wait(cx, |_| tags.reached());
    if edit_again {
        super::replay_ui::replace(&app, cx, "edit-tags", "unsaved-tag");
    }
    let displayed_tag = if edit_again {
        "unsaved-tag"
    } else {
        "stored-tag"
    };
    cx.update(|cx| assert_eq!(app.view.read(cx).tags.read(cx).value(), displayed_tag));
    app.choose(cx, "request-more", "备注");
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let input = ElementId::from(("input", app.view.read(cx).notes.entity_id()));
        w.click(input.clone(), cx);
        w.press("secondary-a", cx);
        w.input("stored note", cx);
        assert_eq!(w.find(input).value(), Some("stored note"));
    })
    .unwrap();
    app.click(cx, "save");
    app.wait(cx, |_| notes.reached());
    {
        let stored = store.blocking_lock().get_by_id(&current).unwrap();
        let proxy = stored.as_proxy().unwrap();
        assert_eq!(proxy.metadata.notes.as_deref(), Some("stored note"));
        assert_eq!(proxy.metadata.tags, ["stored-tag"]);
    }
    app.click(cx, "Response");
    app.click(cx, "replay");
    let editor = cx.update(|cx| app.view.read(cx).ins.replay.clone().unwrap());
    let request = cx.update(|cx| app.view.read(cx).ins.request);
    super::replay_ui::replace(
        &app,
        cx,
        "replay-url",
        "https://draft.example.test/receipts",
    );
    app.click(cx, "replay-tab-body");
    super::replay_ui::replace(&app, cx, "replay-body", "unsent with two receipts");
    notes.release();
    app.wait(cx, |s| {
        s.ins.completed_annotation_receipts.contains(&(
            dataset,
            current.clone(),
            instance,
            Field::Notes,
        ))
    });
    let latest = cx.update(|cx| {
        let s = app.view.read(cx);
        assert!(
            s.ins
                .annotation_drafts
                .is_in_flight(dataset, &current, instance, Field::Tags)
        );
        assert!(s.ins.deferred_304_format);
        assert!(
            s.ins
                .current_304
                .as_ref()
                .unwrap()
                .current_in(&store.blocking_lock())
        );
        s.ins.record.clone().unwrap()
    });
    tags.release();
    app.wait(cx, |s| {
        s.ins.completed_annotation_receipts.contains(&(
            dataset,
            current.clone(),
            instance,
            Field::Tags,
        ))
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, current);
        assert_eq!(s.ins.request, request);
        assert!(Arc::ptr_eq(s.ins.record.as_ref().unwrap(), &latest));
        assert!(
            s.ins
                .current_304
                .as_ref()
                .unwrap()
                .current_in(&store.blocking_lock())
        );
        assert!(s.ins.replay.as_ref() == Some(&editor));
        assert_eq!(
            w.find("replay-url").value(),
            Some("https://draft.example.test/receipts")
        );
        assert_eq!(
            editor.read(cx).body_for_test(w, cx),
            ("unsent with two receipts".to_owned(), true)
        );
        assert!(
            s.ins
                .annotation_drafts
                .get(dataset, &current, instance, Field::Notes)
                .is_none()
        );
        assert_eq!(
            s.ins
                .annotation_drafts
                .get(dataset, &current, instance, Field::Tags)
                .map(|draft| draft.text.as_str()),
            edit_again.then_some("unsaved-tag")
        );
        assert!(
            !s.ins
                .annotation_drafts
                .is_in_flight(dataset, &current, instance, Field::Tags)
        );
    })
    .unwrap();
    let gate = Arc::new(crate::PreviousResponseTestGate::default());
    app.view
        .update(cx, |s, _| s.ins.initial_history_gate = Some(gate.clone()));
    app.click(cx, "replay-cancel");
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, current);
        assert_eq!(s.ins.request, request + 1);
        assert!(!s.ins.deferred_304_format && !s.ins.navigation.loading);
        assert_eq!(s.ins.formatted.previous.as_ref(), Some(&old));
        assert!(w.find("previous-response").visible());
        let proxy = s.ins.record.as_ref().unwrap().as_proxy().unwrap();
        assert_eq!(proxy.metadata.tags, ["stored-tag"]);
        assert_eq!(proxy.metadata.notes.as_deref(), Some("stored note"));
        assert_eq!(s.tags.read(cx).value(), displayed_tag);
        assert_eq!(s.notes.read(cx).value(), "stored note");
        assert!(s.ins.drafts.get(&current) == Some(&editor));
    })
    .unwrap();
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn older_tag_receipt_cannot_roll_back_newer_note_or_304_revision(cx: &mut TestAppContext) {
    reversed_annotation_receipts(cx, false);
}

#[gpui_kit::test]
fn older_tag_receipt_keeps_newer_tag_draft_and_coalesces_history_refresh(cx: &mut TestAppContext) {
    reversed_annotation_receipts(cx, true);
}

#[gpui_kit::test]
fn deferred_commit_rollback_rebinds_304_without_overwriting_editors(cx: &mut TestAppContext) {
    use super::super::annotation_drafts::{Field, ReceiptPause};
    let app = Harness::new(cx);
    let storage = Arc::new(
        app.runtime
            .block_on(proxy::TrafficStorage::memory_for_tests(8)),
    );
    let (old, mut current) = history_records();
    current.metadata.tags = vec!["before".into()];
    current.metadata.notes = Some("unchanged note".into());
    let id = current.id.clone();
    let instance = proxy::TrafficStorage::new_record_instance().unwrap();
    app.runtime.block_on(async {
        assert!(
            storage
                .reserve_record_instance(&id, instance)
                .await
                .unwrap()
        );
        storage
            .save_with_instance(&current, instance)
            .await
            .unwrap();
        storage
            .install_deferred_annotation_commit_failure_for_tests()
            .await
            .unwrap();
    });
    app.owner
        .state
        .service
        .blocking_lock()
        .set_proxy_storage_for_tests(Some(storage.clone()));
    let store = &app.owner.state.traffic_store;
    {
        let mut store = store.blocking_lock();
        store.add_traffic_record(TrafficRecord::Proxy(Box::new(old.clone())));
        let epoch = store.publication_epoch();
        store.add_publication(qianlier::model::traffic::TrafficPublication::tracked(
            TrafficRecord::Proxy(Box::new(current)),
            Some(instance),
            &epoch,
        ));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, id.clone());
    app.wait(cx, |s| s.ins.formatted.previous.as_ref() == Some(&old.id));
    let pause = ReceiptPause::default();
    let original = app.view.update(cx, |s, _| {
        s.ins.annotation_receipt_pauses.insert(
            (s.ins.dataset, id.clone(), Some(instance), Field::Tags),
            pause.clone(),
        );
        s.ins.current_304.clone().unwrap()
    });
    app.choose(cx, "request-more", "标签");
    super::replay_ui::replace(&app, cx, "edit-tags", "failed-save");
    cx.update(|cx| assert_eq!(app.view.read(cx).tags.read(cx).value(), "failed-save"));
    app.click(cx, "save");
    app.wait(cx, |_| pause.reached());
    assert!(original.guard().is_none());
    super::replay_ui::replace(&app, cx, "edit-tags", "newer-draft");
    app.click(cx, "Response");
    app.click(cx, "replay");
    let editor = cx.update(|cx| app.view.read(cx).ins.replay.clone().unwrap());
    let request = cx.update(|cx| app.view.read(cx).ins.request);
    app.click(cx, "replay-tab-body");
    super::replay_ui::replace(&app, cx, "replay-body", "unsent rollback draft");
    pause.release();
    app.wait(cx, |s| {
        s.ins.completed_annotation_receipts.contains(&(
            original.dataset,
            id.clone(),
            Some(instance),
            Field::Tags,
        ))
    });
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let s = app.view.read(cx);
        let version = s.ins.current_304.as_ref().unwrap();
        assert!(version.current_in(&store.blocking_lock()));
        assert_eq!(version.instance, Some(instance));
        assert_eq!(version.revision, original.revision + 2);
        assert_eq!(s.ins.request, request);
        assert!(s.ins.deferred_304_format);
        assert_eq!(s.ins.selected, id);
        assert!(s.ins.replay.as_ref() == Some(&editor));
        assert_eq!(
            editor.read(cx).body_for_test(w, cx),
            ("unsent rollback draft".to_owned(), true)
        );
        assert!(s.ins.annotation_feedback[0].is_some());
        let stored = s.ins.record.as_ref().unwrap().as_proxy().unwrap();
        assert_eq!(stored.metadata.tags, ["before"]);
        assert_eq!(stored.metadata.notes.as_deref(), Some("unchanged note"));
        assert_eq!(s.tags.read(cx).value(), "newer-draft");
        assert_eq!(
            s.ins
                .annotation_drafts
                .get(original.dataset, &id, Some(instance), Field::Tags)
                .unwrap()
                .text,
            "newer-draft"
        );
    })
    .unwrap();
    app.click(cx, "replay-cancel");
    app.wait(cx, |s| {
        s.ins.formatted.previous.as_ref() == Some(&old.id) && !s.ins.navigation.loading
    });
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.request, request + 1);
        assert_eq!(s.ins.selected, id);
        assert!(s.ins.drafts.get(&id) == Some(&editor));
    });
    let persisted = app.runtime.block_on(storage.get(&id)).unwrap().unwrap();
    assert_eq!(persisted.metadata.tags, ["before"]);
    app.choose(cx, "request-more", "标签");
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("edit-tags").value(), Some("newer-draft"));
    })
    .unwrap();
    app.runtime
        .block_on(storage.remove_deferred_annotation_commit_failure_for_tests())
        .unwrap();
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn initial_history_lookup_is_invalidated_on_replay_entry(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let app = Harness::new(cx);
    let (old, current) = history_records();
    let (old_id, current_id) = (old.id.clone(), current.id.clone());
    for record in [old, current] {
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    let gate = Arc::new(crate::PreviousResponseTestGate::default());
    app.view
        .update(cx, |s, _| s.ins.initial_history_gate = Some(gate.clone()));
    app.click(cx, current_id.clone());
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    app.click(cx, "replay");
    let editor = cx.update(|cx| app.view.read(cx).ins.replay.clone().expect("replay editor"));
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert!(s.ins.replay.as_ref() == Some(&editor));
        assert!(s.ins.formatted.previous.is_none());
        assert_eq!(s.ins.selected, current_id);
    });
    app.click(cx, "replay-cancel");
    app.wait(cx, |s| s.ins.formatted.previous.as_ref() == Some(&old_id));
    assert_ui_isolated(&app.owner);
}

#[derive(Clone, Copy, PartialEq)]
enum ReplayWhileReading {
    Active,
    Closed,
    Reopened,
    MissingCandidate,
    RevisedCandidate,
}

fn replay_while_reading_history(cx: &mut TestAppContext, case: ReplayWhileReading) {
    use ReplayWhileReading::*;
    use std::sync::atomic::Ordering;
    let (app, old, current, mut gate, store) = previous_response_barrier_case(cx, "prior");
    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    if case == MissingCandidate {
        assert!(store.blocking_lock().ui_test_remove_hot_proxy(&old));
    }
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    if case == RevisedCandidate {
        store
            .blocking_lock()
            .update_notes(&old, "updated".into())
            .unwrap();
        let retry = Arc::new(crate::PreviousResponseTestGate::default());
        app.view.update(cx, |s, _| {
            s.previous_response_test_gate = Some(retry.clone())
        });
        gate.completion_read_release.notify_one();
        app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
        app.wait(cx, |_| retry.started.load(Ordering::SeqCst));
        retry.release.notify_one();
        app.wait(cx, |_| retry.completion_read_started.load(Ordering::SeqCst));
        gate = retry;
    }
    let url = "https://draft.example.test/edited";
    let body = "unsent history draft";
    app.click(cx, "replay");
    let editor = cx.update(|cx| app.view.read(cx).ins.replay.clone().expect("editor"));
    super::replay_ui::replace(&app, cx, "replay-url", url);
    app.click(cx, "replay-tab-body");
    super::replay_ui::replace(&app, cx, "replay-body", body);
    let check_editor = |cx: &mut TestAppContext| {
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let s = app.view.read(cx);
            assert_eq!(s.ins.selected, current);
            assert!(s.ins.replay.as_ref() == Some(&editor));
            assert_eq!(w.find("replay-url").value(), Some(url));
            assert_eq!(
                editor.read(cx).body_for_test(w, cx),
                (body.to_owned(), true)
            );
        })
        .unwrap();
    };
    check_editor(cx);
    if matches!(case, Closed | Reopened) {
        app.click(cx, "replay-cancel");
        if case == Reopened {
            app.click(cx, "replay");
            app.click(cx, "replay-body");
            check_editor(cx);
        }
    }
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, current);
        assert_eq!(s.ins.formatted.previous.as_ref(), Some(&old));
        assert!(s.ins.back_to_304.is_none());
        assert_eq!(s.notifications.event_count(), 0);
        if case == Closed {
            assert!(s.ins.replay.is_none());
            assert!(s.ins.drafts.get(&current) == Some(&editor));
        }
    });
    if case != Closed {
        check_editor(cx);
        app.click(cx, "replay-cancel");
    }
    app.click(cx, "replay");
    app.click(cx, "replay-body");
    check_editor(cx);
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn history_success_cannot_discard_active_replay(cx: &mut TestAppContext) {
    replay_while_reading_history(cx, ReplayWhileReading::Active);
}

#[gpui_kit::test]
fn history_success_stays_cancelled_after_leaving_replay(cx: &mut TestAppContext) {
    replay_while_reading_history(cx, ReplayWhileReading::Closed);
}

#[gpui_kit::test]
fn history_success_cannot_discard_reopened_replay(cx: &mut TestAppContext) {
    replay_while_reading_history(cx, ReplayWhileReading::Reopened);
}

#[gpui_kit::test]
fn history_miss_cannot_remove_action_during_replay(cx: &mut TestAppContext) {
    replay_while_reading_history(cx, ReplayWhileReading::MissingCandidate);
}

#[gpui_kit::test]
fn history_reread_cannot_discard_active_replay(cx: &mut TestAppContext) {
    replay_while_reading_history(cx, ReplayWhileReading::RevisedCandidate);
}

#[gpui_kit::test]
fn older_history_miss_cannot_hide_a_newer_click(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let (app, old, current, first, store) = previous_response_barrier_case(cx, "original");
    app.click(cx, "previous-response");
    app.wait(cx, |_| first.started.load(Ordering::SeqCst));
    let saved = store.blocking_lock().get_by_id(&old).unwrap();
    assert!(store.blocking_lock().ui_test_remove_hot_proxy(&old));
    first.release.notify_one();
    app.wait(cx, |_| first.completion_read_started.load(Ordering::SeqCst));
    let second = Arc::new(crate::PreviousResponseTestGate::default());
    app.view.update(cx, |s, _| {
        s.previous_response_test_gate = Some(second.clone())
    });
    app.click(cx, "previous-response");
    app.wait(cx, |_| second.started.load(Ordering::SeqCst));
    first.completion_read_release.notify_one();
    app.wait(cx, |_| first.callback_completed.load(Ordering::SeqCst));
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, current);
        assert_eq!(s.ins.formatted.previous.as_ref(), Some(&old));
    });
    store.blocking_lock().add_traffic_record(saved);
    second.release.notify_one();
    app.wait(cx, |_| {
        second.completion_read_started.load(Ordering::SeqCst)
    });
    second.completion_read_release.notify_one();
    app.wait(cx, |_| second.callback_completed.load(Ordering::SeqCst));
    cx.update(|cx| assert_eq!(app.view.read(cx).ins.selected, old));
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn replaced_304_after_history_read_cannot_adopt_previous_response(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;
    let (app, _, current, gate, store) = previous_response_barrier_case(cx, "prior");
    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    let mut replacement = history_records().1;
    replacement.request.path = "/replacement".into();
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(replacement)));
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    cx.update(|cx| {
        let s = app.view.read(cx);
        assert_eq!(s.ins.selected, current);
        assert!(s.ins.back_to_304.is_none());
    });
    assert_ui_isolated(&app.owner);
}

#[gpui_kit::test]
fn same_generation_previous_response_opens_after_second_read(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;

    let old_marker = "same-generation-valid-history";
    let (app, old_id, current_id, gate, store) = previous_response_barrier_case(cx, old_marker);
    assert_ui_isolated(&app.owner);
    let ui_dataset_before = cx.update(|cx| app.view.read(cx).ins.dataset);
    let store_generation_before = store.blocking_lock().generation();
    assert_eq!(store_generation_before, ui_dataset_before);

    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    let generation_read_after_lock_release = gate.completion_read_generation.load(Ordering::SeqCst);
    assert_eq!(generation_read_after_lock_release, store_generation_before);
    assert_ui_isolated(&app.owner);
    println!(
        "positive stage=after_second_read; store_generation_before={store_generation_before}; generation_read={generation_read_after_lock_release}; ui_dataset={ui_dataset_before}; callback_ran={}; callback_completed={}",
        gate.callback_ran.load(Ordering::SeqCst),
        gate.callback_completed.load(Ordering::SeqCst),
    );

    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    assert_ui_isolated(&app.owner);
    let (selected, detail_id, status, old_body_visible, backlink, tab, feedback) =
        cx.update(|cx| {
            let s = app.view.read(cx);
            let record = s.ins.record.as_ref().and_then(|record| record.as_proxy());
            let body_visible = record
                .and_then(|record| record.response.as_ref())
                .and_then(|response| response.body.as_ref())
                .is_some_and(|body| body_text_contains(body, old_marker));
            (
                s.ins.selected.clone(),
                record.map(|record| record.id.clone()),
                record.and_then(|record| {
                    record
                        .response
                        .as_ref()
                        .map(|response| response.status_code)
                }),
                body_visible,
                s.ins.back_to_304.as_ref().map(|origin| origin.id.clone()),
                s.ins.tab,
                s.notifications.event_count(),
            )
        });
    println!(
        "positive stage=callback_complete; selected={selected}; detail_id={detail_id:?}; status={status:?}; old_body_visible={old_body_visible}; backlink={backlink:?}; tab={tab}; feedback={feedback}; callback_ran={}; callback_completed={}",
        gate.callback_ran.load(Ordering::SeqCst),
        gate.callback_completed.load(Ordering::SeqCst),
    );
    assert_eq!(selected, old_id);
    assert_eq!(detail_id.as_deref(), Some(old_id.as_str()));
    assert_eq!(status, Some(200));
    assert!(old_body_visible);
    assert_eq!(backlink.as_deref(), Some(current_id.as_str()));
}

#[gpui_kit::test]
fn store_replacement_after_second_read_is_rejected(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;

    let stale_marker = "same-generation-read-stale-200";
    let replacement_marker = "post-read-replacement-200";
    let (app, old_id, current_id, gate, store) = previous_response_barrier_case(cx, stale_marker);
    let ui_dataset_before = cx.update(|cx| app.view.read(cx).ins.dataset);
    let store_generation_before = store.blocking_lock().generation();
    assert_eq!(store_generation_before, ui_dataset_before);

    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    let generation_read_after_lock_release = gate.completion_read_generation.load(Ordering::SeqCst);
    assert_eq!(generation_read_after_lock_release, store_generation_before);
    assert_ui_isolated(&app.owner);
    println!(
        "race stage=after_second_read_before_replace; store_generation_before={store_generation_before}; generation_read={generation_read_after_lock_release}; ui_dataset={ui_dataset_before}; callback_ran={}; callback_completed={}",
        gate.callback_ran.load(Ordering::SeqCst),
        gate.callback_completed.load(Ordering::SeqCst),
    );

    // Each temporary guard ends at its statement; no store guard spans a UI wait.
    store.blocking_lock().clear().expect("clear test store");
    let mut replacement = proxy::mock::create_mock_traffic_records().remove(0);
    replacement.id = old_id.clone();
    replacement.request.uri = "http://replacement-after-read.test/object".into();
    replacement.request.host = Some("replacement-after-read.test".into());
    replacement.request.path = "/object".into();
    let response = replacement.response.as_mut().expect("replacement response");
    response.body = Some(proxy::BodyRecord::new_text(
        replacement_marker.into(),
        false,
    ));
    response.body_omitted = false;
    response.content_length = Some(replacement_marker.len() as u64);
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(replacement)));
    let store_generation_after_replace = store.blocking_lock().generation();
    assert_ne!(
        store_generation_after_replace,
        generation_read_after_lock_release
    );
    let (ui_dataset_while_blocked, selected_while_blocked, detail_status_while_blocked) = cx
        .update(|cx| {
            let s = app.view.read(cx);
            (
                s.ins.dataset,
                s.ins.selected.clone(),
                s.ins
                    .record
                    .as_ref()
                    .and_then(|record| record.as_proxy())
                    .and_then(|record| record.response.as_ref())
                    .map(|response| response.status_code),
            )
        });
    assert_eq!(ui_dataset_while_blocked, ui_dataset_before);
    assert_eq!(selected_while_blocked, current_id);
    assert_eq!(detail_status_while_blocked, Some(304));

    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    assert_ui_isolated(&app.owner);
    let (
        selected,
        detail_id,
        status,
        stale_body_visible,
        replacement_body_visible,
        backlink,
        tab,
        feedback,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s.ins.record.as_ref().and_then(|record| record.as_proxy());
        let body = record
            .and_then(|record| record.response.as_ref())
            .and_then(|response| response.body.as_ref());
        (
            s.ins.selected.clone(),
            record.map(|record| record.id.clone()),
            record.and_then(|record| {
                record
                    .response
                    .as_ref()
                    .map(|response| response.status_code)
            }),
            body.is_some_and(|body| body_text_contains(body, stale_marker)),
            body.is_some_and(|body| body_text_contains(body, replacement_marker)),
            s.ins.back_to_304.as_ref().map(|origin| origin.id.clone()),
            s.ins.tab,
            s.notifications.event_count(),
        )
    });
    println!(
        "race stage=callback_complete; store_generation_before={store_generation_before}; generation_read={generation_read_after_lock_release}; store_generation_after_replace={store_generation_after_replace}; ui_dataset_before={ui_dataset_before}; ui_dataset_after={}; selected={selected}; detail_id={detail_id:?}; status={status:?}; stale_body_visible={stale_body_visible}; replacement_body_visible={replacement_body_visible}; backlink={backlink:?}; tab={tab}; feedback={feedback}; callback_ran={}; callback_completed={}",
        cx.update(|cx| app.view.read(cx).ins.dataset),
        gate.callback_ran.load(Ordering::SeqCst),
        gate.callback_completed.load(Ordering::SeqCst),
    );
    // Positive expectations intentionally remain strict: the callback snapshot
    // must not resurrect the pre-replacement 200 or create a return backlink.
    assert!(
        selected == current_id
            && detail_id.as_deref() == Some(current_id.as_str())
            && status == Some(304)
            && !stale_body_visible
            && !replacement_body_visible
            && backlink.is_none(),
        "stale callback applied after its second generation read: selected={selected}, detail_id={detail_id:?}, status={status:?}, stale_body_visible={stale_body_visible}, replacement_body_visible={replacement_body_visible}, backlink={backlink:?}, tab={tab}, feedback={feedback}"
    );
}

#[gpui_kit::test]
fn same_generation_source_swap_after_second_read_rejects_old_history(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;

    let loaded_marker = "same-generation-loaded-history-200";
    let stored_replacement_marker = "same-generation-source-mismatch-200";
    let (app, old_id, current_id, gate, store) = previous_response_barrier_case(cx, loaded_marker);
    let (ui_dataset_before, request_before, epoch_before) = cx.update(|cx| {
        let s = app.view.read(cx);
        (s.ins.dataset, s.ins.request, s.ins.selection_epoch)
    });
    let store_generation_before = store.blocking_lock().generation();
    assert_eq!(store_generation_before, ui_dataset_before);

    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    let (loaded_source, loaded_marker_visible) = {
        let store = store.blocking_lock();
        let candidate = store
            .hot_records()
            .iter()
            .find(|record| qianlier::model::traffic::record_id(record) == Some(old_id.as_str()))
            .and_then(|record| record.as_proxy())
            .expect("matching synthetic 200 remained in memory after candidate lookup");
        let body_visible = candidate
            .response
            .as_ref()
            .and_then(|response| response.body.as_ref())
            .is_some_and(|body| body_text_contains(body, loaded_marker));
        (candidate.metadata.source, body_visible)
    };
    assert_eq!(loaded_source, proxy::TrafficSource::Proxy);
    assert!(loaded_marker_visible);

    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    let generation_read_after_lock_release = gate.completion_read_generation.load(Ordering::SeqCst);
    assert_eq!(generation_read_after_lock_release, store_generation_before);
    assert_ui_isolated(&app.owner);
    println!(
        "source-swap stage=after_second_read; loaded_id={old_id}; loaded_source={loaded_source:?}; loaded_body_marker_visible={loaded_marker_visible}; store_generation_before={store_generation_before}; generation_read={generation_read_after_lock_release}; ui_dataset={ui_dataset_before}; request={request_before}; selection_epoch={epoch_before}; callback_ran={}; callback_completed={}",
        gate.callback_ran.load(Ordering::SeqCst),
        gate.callback_completed.load(Ordering::SeqCst),
    );

    let mut replacement = proxy::mock::create_mock_traffic_records().remove(0);
    replacement.id = old_id.clone();
    replacement.metadata.source = proxy::TrafficSource::Tunnel;
    replacement.request.uri = "http://same-generation-source-swap.test/object".into();
    replacement.request.host = Some("same-generation-source-swap.test".into());
    replacement.request.path = "/object".into();
    let replacement_response = replacement.response.as_mut().expect("replacement response");
    replacement_response.body = Some(proxy::BodyRecord::new_text(
        stored_replacement_marker.into(),
        false,
    ));
    replacement_response.body_omitted = false;
    replacement_response.content_length = Some(stored_replacement_marker.len() as u64);
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(replacement)));

    let (generation_after_replace, stored_source, stored_marker_visible) = {
        let store = store.blocking_lock();
        let candidate = store
            .hot_records()
            .iter()
            .find(|record| qianlier::model::traffic::record_id(record) == Some(old_id.as_str()))
            .and_then(|record| record.as_proxy())
            .expect("same-ID synthetic replacement exists in the store");
        let body_visible = candidate
            .response
            .as_ref()
            .and_then(|response| response.body.as_ref())
            .is_some_and(|body| body_text_contains(body, stored_replacement_marker));
        (store.generation(), candidate.metadata.source, body_visible)
    };
    assert_eq!(generation_after_replace, generation_read_after_lock_release);
    assert_eq!(stored_source, proxy::TrafficSource::Tunnel);
    assert!(stored_marker_visible);
    let current_304 = cx.update(|cx| {
        app.view
            .read(cx)
            .ins
            .record
            .as_ref()
            .and_then(|record| record.as_proxy())
            .cloned()
            .expect("current synthetic 304 remains selected")
    });
    let stored_replacement = {
        let store = store.blocking_lock();
        store
            .hot_records()
            .iter()
            .find(|record| qianlier::model::traffic::record_id(record) == Some(old_id.as_str()))
            .and_then(|record| record.as_proxy())
            .cloned()
            .expect("same-ID replacement remains in the in-memory store")
    };
    let replacement_is_invalid =
        !crate::inspector::body_view::history::matches(&current_304, &stored_replacement);
    assert!(replacement_is_invalid);
    let (
        ui_dataset_while_blocked,
        selected_while_blocked,
        detail_id_while_blocked,
        status_while_blocked,
        request_while_blocked,
        epoch_while_blocked,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let current = s.ins.record.as_ref().and_then(|record| record.as_proxy());
        (
            s.ins.dataset,
            s.ins.selected.clone(),
            current.map(|record| record.id.clone()),
            current.and_then(|record| {
                record
                    .response
                    .as_ref()
                    .map(|response| response.status_code)
            }),
            s.ins.request,
            s.ins.selection_epoch,
        )
    });
    assert_eq!(ui_dataset_while_blocked, ui_dataset_before);
    assert_eq!(selected_while_blocked, current_id);
    assert_eq!(
        detail_id_while_blocked.as_deref(),
        Some(current_id.as_str())
    );
    assert_eq!(status_while_blocked, Some(304));
    assert_eq!(request_while_blocked, request_before);
    assert_eq!(epoch_while_blocked, epoch_before);
    assert_ui_isolated(&app.owner);
    println!(
        "source-swap stage=replacement_verified_before_callback; store_generation={generation_after_replace}; ui_dataset={ui_dataset_while_blocked}; stored_source={stored_source:?}; stored_replacement_body_visible={stored_marker_visible}; replacement_is_invalid={replacement_is_invalid}; selected={selected_while_blocked}; detail_id={detail_id_while_blocked:?}; status={status_while_blocked:?}; request={request_while_blocked}; selection_epoch={epoch_while_blocked}"
    );

    finish_history_reread(&app, cx, &gate);
    cx.update(|cx| assert!(app.view.read(cx).ins.formatted.previous.is_none()));
    assert_ui_isolated(&app.owner);
    let (
        selected,
        detail_id,
        status,
        loaded_body_visible,
        stored_replacement_body_visible,
        backlink,
        tab,
        request,
        epoch,
        feedback,
        notice,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s.ins.record.as_ref().and_then(|record| record.as_proxy());
        let body = record
            .and_then(|record| record.response.as_ref())
            .and_then(|response| response.body.as_ref());
        (
            s.ins.selected.clone(),
            record.map(|record| record.id.clone()),
            record.and_then(|record| {
                record
                    .response
                    .as_ref()
                    .map(|response| response.status_code)
            }),
            body.is_some_and(|body| body_text_contains(body, loaded_marker)),
            body.is_some_and(|body| body_text_contains(body, stored_replacement_marker)),
            s.ins.back_to_304.as_ref().map(|origin| origin.id.clone()),
            s.ins.tab,
            s.ins.request,
            s.ins.selection_epoch,
            s.notifications.event_count(),
            s.ins.formatted.notice,
        )
    });
    let hint = cx
        .update_window(app.window, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("previous-response-recovery-hint")
                .map(|hint| (hint.visible(), hint.label().map(str::to_owned)))
        })
        .unwrap();
    println!(
        "source-swap stage=callback_complete; store_generation={generation_after_replace}; ui_dataset={}; selected={selected}; detail_id={detail_id:?}; status={status:?}; loaded_body_visible={loaded_body_visible}; stored_replacement_body_visible={stored_replacement_body_visible}; backlink={backlink:?}; tab={tab}; request={request}; selection_epoch={epoch}; feedback={feedback}; notice_present={}; hint={hint:?}; callback_ran={}; callback_completed={}",
        cx.update(|cx| app.view.read(cx).ins.dataset),
        notice.is_some(),
        gate.callback_ran.load(Ordering::SeqCst),
        gate.callback_completed.load(Ordering::SeqCst),
    );
    assert!(
        selected == current_id
            && detail_id.as_deref() == Some(current_id.as_str())
            && status == Some(304)
            && !loaded_body_visible
            && !stored_replacement_body_visible
            && backlink.is_none()
            && request == request_before
            && epoch == epoch_before,
        "stale or mismatched same-generation candidate was adopted: selected={selected}, detail_id={detail_id:?}, status={status:?}, loaded_body_visible={loaded_body_visible}, stored_replacement_body_visible={stored_replacement_body_visible}, backlink={backlink:?}, tab={tab}, request={request}, selection_epoch={epoch}, feedback={feedback}, notice_present={}, hint={hint:?}",
        notice.is_some()
    );
}

fn insert_unrelated_capacity_records(
    store: &std::sync::Arc<tokio::sync::Mutex<qianlier::model::traffic::TrafficStore>>,
    count: usize,
) {
    let mut template = proxy::mock::create_mock_traffic_records().remove(0);
    let response = template
        .response
        .as_mut()
        .expect("capacity fixture response");
    response.body = None;
    response.content_length = None;
    response.body_omitted = false;
    let mut store = store.blocking_lock();
    for index in 0..count {
        let mut record = template.clone();
        record.id = format!("capacity-unrelated-{index}");
        record.request.uri = format!("http://capacity-{index}.test/object");
        record.request.host = Some(format!("capacity-{index}.test"));
        record.request.path = "/object".into();
        store.add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
    }
}

#[gpui_kit::test]
fn unrelated_capacity_insert_preserves_valid_history_and_return(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;

    let old_marker = "capacity-positive-history-200";
    let (app, old_id, current_id, gate, store) = previous_response_barrier_case(cx, old_marker);
    assert_ui_isolated(&app.owner);
    let (ui_dataset_before, request_before, epoch_before) = cx.update(|cx| {
        let s = app.view.read(cx);
        (s.ins.dataset, s.ins.request, s.ins.selection_epoch)
    });
    let store_generation_before = store.blocking_lock().generation();
    assert_eq!(store_generation_before, ui_dataset_before);

    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    let read_generation = gate.completion_read_generation.load(Ordering::SeqCst);
    assert_eq!(read_generation, store_generation_before);
    assert_ui_isolated(&app.owner);

    insert_unrelated_capacity_records(&store, 1);
    let (generation_after_insert, old_still_stored, current_still_stored, count) = {
        let store = store.blocking_lock();
        let ids = store
            .hot_records()
            .iter()
            .filter_map(|record| qianlier::model::traffic::record_id(record))
            .collect::<Vec<_>>();
        (
            store.generation(),
            ids.iter().any(|id| *id == old_id),
            ids.iter().any(|id| *id == current_id),
            ids.len(),
        )
    };
    assert_eq!(generation_after_insert, read_generation);
    assert!(old_still_stored && current_still_stored);
    assert_eq!(count, 3);
    let (
        selected_before_release,
        detail_before_release,
        request_before_release,
        epoch_before_release,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.ins.selected.clone(),
            s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .map(|record| record.id.clone()),
            s.ins.request,
            s.ins.selection_epoch,
        )
    });
    assert_eq!(selected_before_release, current_id);
    assert_eq!(detail_before_release.as_deref(), Some(current_id.as_str()));
    assert_eq!(request_before_release, request_before);
    assert_eq!(epoch_before_release, epoch_before);
    assert_ui_isolated(&app.owner);
    println!(
        "capacity-positive stage=insert_verified; generation={generation_after_insert}; hot_count={count}; old_200_stored={old_still_stored}; current_304_stored={current_still_stored}; selected={selected_before_release}; detail={detail_before_release:?}; request={request_before_release}; epoch={epoch_before_release}"
    );

    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    assert_ui_isolated(&app.owner);
    let (selected_200, detail_200, status_200, backlink_200, old_body_visible) = cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s.ins.record.as_ref().and_then(|record| record.as_proxy());
        let body_visible = record
            .and_then(|record| record.response.as_ref())
            .and_then(|response| response.body.as_ref())
            .is_some_and(|body| body_text_contains(body, old_marker));
        (
            s.ins.selected.clone(),
            record.map(|record| record.id.clone()),
            record.and_then(|record| {
                record
                    .response
                    .as_ref()
                    .map(|response| response.status_code)
            }),
            s.ins.back_to_304.as_ref().map(|origin| origin.id.clone()),
            body_visible,
        )
    });
    assert_eq!(selected_200, old_id);
    assert_eq!(detail_200.as_deref(), Some(old_id.as_str()));
    assert_eq!(status_200, Some(200));
    assert_eq!(backlink_200.as_deref(), Some(current_id.as_str()));
    assert!(old_body_visible);
    app.click(cx, "return-304");
    app.wait(cx, |s| {
        s.ins.selected == current_id
            && s.ins.back_to_304.is_none()
            && s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .is_some_and(|record| {
                    record.id == current_id
                        && record
                            .response
                            .as_ref()
                            .is_some_and(|response| response.status_code == 304)
                })
    });
    assert!(gate.callback_ran.load(Ordering::SeqCst));
    assert!(gate.callback_completed.load(Ordering::SeqCst));
    assert_ui_isolated(&app.owner);
    println!(
        "capacity-positive stage=returned; generation={}; selected={}; detail={}; status=304; backlink=false; tab={}; request_before={request_before}; epoch_before={epoch_before}; feedback={}; callback_ran={}; callback_completed={}",
        store.blocking_lock().generation(),
        cx.update(|cx| app.view.read(cx).ins.selected.clone()),
        cx.update(|cx| app
            .view
            .read(cx)
            .ins
            .record
            .as_ref()
            .and_then(|record| record.as_proxy())
            .map(|record| record.id.clone())
            .unwrap_or_default()),
        cx.update(|cx| app.view.read(cx).ins.tab),
        cx.update(|cx| app.view.read(cx).notifications.event_count()),
        gate.callback_ran.load(Ordering::SeqCst),
        gate.callback_completed.load(Ordering::SeqCst),
    );
}

#[gpui_kit::test]
fn capacity_eviction_after_second_read_keeps_current_304(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;

    let evicted_marker = "capacity-evicted-history-200";
    let (app, old_id, current_id, gate, store) = previous_response_barrier_case(cx, evicted_marker);
    assert_ui_isolated(&app.owner);
    let (ui_dataset_before, request_before, epoch_before, tab_before) = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.ins.dataset,
            s.ins.request,
            s.ins.selection_epoch,
            s.ins.tab,
        )
    });
    let store_generation_before = store.blocking_lock().generation();
    assert_eq!(store_generation_before, ui_dataset_before);

    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    let read_generation = gate.completion_read_generation.load(Ordering::SeqCst);
    assert_eq!(read_generation, store_generation_before);
    assert_ui_isolated(&app.owner);

    // TrafficStore's production MAX_RECORDS is 5,000. Starting with [304, 200],
    // 4,999 unrelated, body-less Proxy records exercise one ordinary tail eviction.
    insert_unrelated_capacity_records(&store, 4_999);
    let (generation_after_insert, old_still_stored, current_still_stored, count) = {
        let store = store.blocking_lock();
        let ids = store
            .hot_records()
            .iter()
            .filter_map(|record| qianlier::model::traffic::record_id(record))
            .collect::<Vec<_>>();
        (
            store.generation(),
            ids.iter().any(|id| *id == old_id),
            ids.iter().any(|id| *id == current_id),
            ids.len(),
        )
    };
    assert_eq!(generation_after_insert, read_generation);
    assert!(!old_still_stored);
    assert!(current_still_stored);
    assert_eq!(count, 5_000);
    let (
        selected_before_release,
        detail_before_release,
        status_before_release,
        request_before_release,
        epoch_before_release,
        tab_before_release,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let current = s.ins.record.as_ref().and_then(|record| record.as_proxy());
        (
            s.ins.selected.clone(),
            current.map(|record| record.id.clone()),
            current.and_then(|record| {
                record
                    .response
                    .as_ref()
                    .map(|response| response.status_code)
            }),
            s.ins.request,
            s.ins.selection_epoch,
            s.ins.tab,
        )
    });
    assert_eq!(selected_before_release, current_id);
    assert_eq!(detail_before_release.as_deref(), Some(current_id.as_str()));
    assert_eq!(status_before_release, Some(304));
    assert_eq!(request_before_release, request_before);
    assert_eq!(epoch_before_release, epoch_before);
    assert_eq!(tab_before_release, tab_before);
    assert_ui_isolated(&app.owner);
    println!(
        "capacity-eviction stage=eviction_verified; production_max_records=5000; inserted=4999; generation_before={store_generation_before}; generation_after={generation_after_insert}; old_200_stored={old_still_stored}; current_304_stored={current_still_stored}; hot_count={count}; selected={selected_before_release}; detail={detail_before_release:?}; status={status_before_release:?}; request={request_before_release}; epoch={epoch_before_release}; tab={tab_before_release}"
    );

    finish_history_reread(&app, cx, &gate);
    cx.update(|cx| assert!(app.view.read(cx).ins.formatted.previous.is_none()));
    assert_ui_isolated(&app.owner);
    let (
        selected,
        detail_id,
        status,
        old_body_visible,
        backlink,
        tab,
        request,
        epoch,
        feedback,
        notice,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s.ins.record.as_ref().and_then(|record| record.as_proxy());
        let body_visible = record
            .and_then(|record| record.response.as_ref())
            .and_then(|response| response.body.as_ref())
            .is_some_and(|body| body_text_contains(body, evicted_marker));
        (
            s.ins.selected.clone(),
            record.map(|record| record.id.clone()),
            record.and_then(|record| {
                record
                    .response
                    .as_ref()
                    .map(|response| response.status_code)
            }),
            body_visible,
            s.ins.back_to_304.as_ref().map(|origin| origin.id.clone()),
            s.ins.tab,
            s.ins.request,
            s.ins.selection_epoch,
            s.notifications.event_count(),
            s.ins.formatted.notice,
        )
    });
    let hint = cx
        .update_window(app.window, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("previous-response-recovery-hint")
                .map(|hint| (hint.visible(), hint.label().map(str::to_owned)))
        })
        .unwrap();
    println!(
        "capacity-eviction stage=callback_complete; generation={}; selected={selected}; detail_id={detail_id:?}; status={status:?}; old_body_visible={old_body_visible}; backlink={backlink:?}; tab={tab}; request={request}; epoch={epoch}; feedback={feedback}; notice_present={}; hint={hint:?}; callback_ran={}; callback_completed={}",
        store.blocking_lock().generation(),
        notice.is_some(),
        gate.callback_ran.load(Ordering::SeqCst),
        gate.callback_completed.load(Ordering::SeqCst),
    );
    assert!(
        selected == current_id
            && detail_id.as_deref() == Some(current_id.as_str())
            && status == Some(304)
            && !old_body_visible
            && backlink.is_none()
            && request == request_before
            && epoch == epoch_before,
        "evicted history candidate was adopted after capacity eviction: selected={selected}, detail_id={detail_id:?}, status={status:?}, old_body_visible={old_body_visible}, backlink={backlink:?}, tab={tab}, request={request}, epoch={epoch}, feedback={feedback}, notice_present={}, hint={hint:?}",
        notice.is_some()
    );
}

fn run_single_field_history_replacement(
    cx: &mut TestAppContext,
    field: &str,
    loaded_marker: &str,
    stored_marker: &str,
    mutate: impl FnOnce(&mut proxy::TrafficRecord),
    expected_matches: bool,
) {
    use std::sync::atomic::Ordering;

    let (app, old_id, current_id, gate, store) = previous_response_barrier_case(cx, loaded_marker);
    assert_ui_isolated(&app.owner);
    let (ui_dataset_before, request_before, epoch_before, tab_before) = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.ins.dataset,
            s.ins.request,
            s.ins.selection_epoch,
            s.ins.tab,
        )
    });
    let generation_before = store.blocking_lock().generation();
    assert_eq!(generation_before, ui_dataset_before);

    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    let generation_read = gate.completion_read_generation.load(Ordering::SeqCst);
    assert_eq!(generation_read, generation_before);

    let (loaded_record, loaded_body_visible) = {
        let store = store.blocking_lock();
        let candidate = store
            .hot_records()
            .iter()
            .find(|record| qianlier::model::traffic::record_id(record) == Some(old_id.as_str()))
            .and_then(|record| record.as_proxy())
            .expect("history 200 remains in memory after candidate read");
        (
            candidate.clone(),
            candidate
                .response
                .as_ref()
                .and_then(|response| response.body.as_ref())
                .is_some_and(|body| body_text_contains(body, loaded_marker)),
        )
    };
    assert!(loaded_body_visible);
    assert_ui_isolated(&app.owner);
    println!(
        "{field} stage=after_second_read_before_replacement; old_id={old_id}; current_id={current_id}; generation_before={generation_before}; generation_read={generation_read}; ui_dataset={ui_dataset_before}; loaded_source={:?}; loaded_uri={}; loaded_path={}; loaded_body_marker_visible={loaded_body_visible}; request={request_before}; selection_epoch={epoch_before}; tab={tab_before}; callback_ran={}; callback_completed={}",
        loaded_record.metadata.source,
        loaded_record.request.uri,
        loaded_record.request.path,
        gate.callback_ran.load(Ordering::SeqCst),
        gate.callback_completed.load(Ordering::SeqCst),
    );
    let mut replacement = loaded_record.clone();
    mutate(&mut replacement);
    let changed_source = loaded_record.metadata.source != replacement.metadata.source;
    let changed_uri = loaded_record.request.uri != replacement.request.uri;
    let changed_path = loaded_record.request.path != replacement.request.path;
    let response = replacement.response.as_ref().expect("replacement response");
    let stored_marker_visible = response
        .body
        .as_ref()
        .is_some_and(|body| body_text_contains(body, stored_marker));
    let original_response = loaded_record.response.as_ref().expect("loaded response");
    let original_body = original_response
        .body
        .as_ref()
        .expect("loaded response body");
    let changed_body_bytes = loaded_marker != stored_marker
        && body_text_contains(original_body, loaded_marker)
        && stored_marker_visible;
    match field {
        "source-only" => {
            assert!(changed_source && !changed_uri && !changed_path && !changed_body_bytes)
        }
        "path-only" => {
            assert!(!changed_source && changed_uri && changed_path && !changed_body_bytes)
        }
        "body-only" => {
            assert!(!changed_source && !changed_uri && !changed_path && changed_body_bytes)
        }
        _ => panic!("unknown one-field case {field}"),
    }
    let current_304 = cx.update(|cx| {
        app.view
            .read(cx)
            .ins
            .record
            .as_ref()
            .and_then(|record| record.as_proxy())
            .cloned()
            .expect("current synthetic 304 remains selected")
    });
    let match_result = crate::inspector::body_view::history::matches(&current_304, &replacement);
    assert_eq!(match_result, expected_matches);
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(replacement)));

    let (
        generation_after_replace,
        stored_candidate,
        stored_uri,
        stored_source,
        stored_body_len,
        stored_marker_visible,
    ) = {
        let store = store.blocking_lock();
        let candidate = store
            .hot_records()
            .iter()
            .find(|record| qianlier::model::traffic::record_id(record) == Some(old_id.as_str()))
            .and_then(|record| record.as_proxy())
            .expect("same-ID replacement remains stored");
        let response = candidate.response.as_ref().expect("stored response");
        (
            store.generation(),
            candidate.clone(),
            candidate.request.uri.clone(),
            candidate.metadata.source,
            response.body.as_ref().map(|body| body.size),
            response
                .body
                .as_ref()
                .is_some_and(|body| body_text_contains(body, stored_marker)),
        )
    };
    let stored_match_result =
        crate::inspector::body_view::history::matches(&current_304, &stored_candidate);
    assert_eq!(stored_match_result, expected_matches);
    assert_eq!(generation_after_replace, generation_read);
    assert!(stored_marker_visible);
    let (
        selected_before_release,
        detail_before_release,
        request_before_release,
        epoch_before_release,
        tab_before_release,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.ins.selected.clone(),
            s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .map(|record| record.id.clone()),
            s.ins.request,
            s.ins.selection_epoch,
            s.ins.tab,
        )
    });
    assert_eq!(selected_before_release, current_id);
    assert_eq!(detail_before_release.as_deref(), Some(current_id.as_str()));
    assert_eq!(request_before_release, request_before);
    assert_eq!(epoch_before_release, epoch_before);
    assert_eq!(tab_before_release, tab_before);
    assert_ui_isolated(&app.owner);
    println!(
        "{field} stage=replacement_verified_before_callback; generation={generation_after_replace}; history_matches_before_store={match_result}; history_matches_stored={stored_match_result}; stored_source={stored_source:?}; stored_uri={stored_uri}; stored_body_len={stored_body_len:?}; stored_marker_visible={stored_marker_visible}; selected={selected_before_release}; detail={detail_before_release:?}; request={request_before_release}; epoch={epoch_before_release}; tab={tab_before_release}"
    );

    finish_history_reread(&app, cx, &gate);
    cx.update(|cx| assert!(app.view.read(cx).ins.formatted.previous.is_none()));
    assert_ui_isolated(&app.owner);
    let (
        selected,
        detail_id,
        status,
        loaded_body_visible,
        stored_body_visible,
        backlink,
        tab,
        request,
        epoch,
        feedback,
        notice,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s.ins.record.as_ref().and_then(|record| record.as_proxy());
        let body = record
            .and_then(|record| record.response.as_ref())
            .and_then(|response| response.body.as_ref());
        (
            s.ins.selected.clone(),
            record.map(|record| record.id.clone()),
            record.and_then(|record| {
                record
                    .response
                    .as_ref()
                    .map(|response| response.status_code)
            }),
            body.is_some_and(|body| body_text_contains(body, loaded_marker)),
            body.is_some_and(|body| body_text_contains(body, stored_marker)),
            s.ins.back_to_304.as_ref().map(|origin| origin.id.clone()),
            s.ins.tab,
            s.ins.request,
            s.ins.selection_epoch,
            s.notifications.event_count(),
            s.ins.formatted.notice,
        )
    });
    let hint = cx
        .update_window(app.window, |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find("previous-response-recovery-hint")
                .map(|hint| (hint.visible(), hint.label().map(str::to_owned)))
        })
        .unwrap();
    println!(
        "{field} stage=callback_complete; generation={}; ui_dataset={}; history_matches_stored={stored_match_result}; selected={selected}; detail_id={detail_id:?}; status={status:?}; loaded_body_visible={loaded_body_visible}; stored_body_visible={stored_body_visible}; backlink={backlink:?}; tab={tab}; request={request}; epoch={epoch}; feedback={feedback}; notice_present={}; hint={hint:?}; callback_ran={}; callback_completed={}",
        store.blocking_lock().generation(),
        cx.update(|cx| app.view.read(cx).ins.dataset),
        notice.is_some(),
        gate.callback_ran.load(Ordering::SeqCst),
        gate.callback_completed.load(Ordering::SeqCst),
    );

    if expected_matches {
        assert_eq!(
            selected, old_id,
            "a verified replacement must be adopted after the final read"
        );
        assert!(stored_body_visible);
        assert!(
            (selected == current_id
                && detail_id.as_deref() == Some(current_id.as_str())
                && status == Some(304)
                && !loaded_body_visible
                && !stored_body_visible
                && backlink.is_none())
                || (selected == old_id
                    && detail_id.as_deref() == Some(old_id.as_str())
                    && status == Some(200)
                    && !loaded_body_visible
                    && stored_body_visible
                    && backlink.as_deref() == Some(current_id.as_str())),
            "body-only update produced a stale response or invalid detail: selected={selected}, detail_id={detail_id:?}, status={status:?}, loaded_body_visible={loaded_body_visible}, stored_body_visible={stored_body_visible}, backlink={backlink:?}"
        );
    } else {
        assert!(
            selected == current_id
                && detail_id.as_deref() == Some(current_id.as_str())
                && status == Some(304)
                && !loaded_body_visible
                && !stored_body_visible
                && backlink.is_none()
                && request == request_before
                && epoch == epoch_before,
            "mismatched same-generation candidate was adopted: selected={selected}, detail_id={detail_id:?}, status={status:?}, loaded_body_visible={loaded_body_visible}, stored_body_visible={stored_body_visible}, backlink={backlink:?}, request={request}, epoch={epoch}, tab={tab}, feedback={feedback}, notice_present={}, hint={hint:?}",
            notice.is_some()
        );
    }
}

#[gpui_kit::test]
fn same_generation_source_only_swap_after_second_read_preserves_304(cx: &mut TestAppContext) {
    let old_marker = "source-only-history-v1";
    let replacement_marker = "source-only-history-v1";
    run_single_field_history_replacement(
        cx,
        "source-only",
        old_marker,
        replacement_marker,
        |record| record.metadata.source = proxy::TrafficSource::Tunnel,
        false,
    );
}

#[gpui_kit::test]
fn same_generation_uri_path_only_swap_after_second_read_preserves_304(cx: &mut TestAppContext) {
    let old_marker = "path-only-history-v1";
    let replacement_marker = "path-only-history-v1";
    run_single_field_history_replacement(
        cx,
        "path-only",
        old_marker,
        replacement_marker,
        |record| {
            let uri = record.request.uri.clone();
            let (origin, suffix) = uri.split_once("//").expect("HTTP fixture authority");
            let (authority, uri_path_and_query) =
                suffix.split_once('/').expect("HTTP fixture path");
            let (old_uri_path, query) = uri_path_and_query
                .split_once('?')
                .map(|(path, query)| (path, format!("?{query}")))
                .unwrap_or((uri_path_and_query, String::new()));
            let old_uri_path = format!("/{}", old_uri_path.trim_start_matches('/'));
            let (old_record_path, record_query) = record
                .request
                .path
                .split_once('?')
                .map(|(path, query)| (path, format!("?{query}")))
                .unwrap_or((&record.request.path, String::new()));
            assert_eq!(record_query, query);
            assert!(old_record_path.ends_with(&old_uri_path));
            let new_path = format!(
                "{}/path-only-replacement",
                old_uri_path.trim_end_matches('/')
            );
            record.request.path = format!("{new_path}{record_query}");
            record.request.uri = format!("{origin}//{authority}{new_path}{query}");
        },
        false,
    );
}

#[gpui_kit::test]
fn same_generation_body_only_swap_after_second_read_uses_latest_body(cx: &mut TestAppContext) {
    let old_marker = "body-only-history-v1";
    let replacement_marker = "body-only-history-v2";
    assert_eq!(old_marker.len(), replacement_marker.len());
    run_single_field_history_replacement(
        cx,
        "body-only",
        old_marker,
        replacement_marker,
        |record| {
            let response = record.response.as_mut().expect("body-only response");
            response.body = Some(proxy::BodyRecord::new_text(
                replacement_marker.into(),
                false,
            ));
            response.body_omitted = false;
            response.content_length = Some(replacement_marker.len() as u64);
        },
        true,
    );
}

fn run_annotation_swap_after_second_read(cx: &mut TestAppContext, update: Option<&str>) {
    use std::sync::atomic::Ordering;

    let marker = "annotation-history-body";
    let draft_304 = "draft-only-for-304";
    let (app, old_id, current_id, gate, store) = previous_response_barrier_case(cx, marker);
    app.choose(cx, "request-more", "备注");
    let notes_input =
        cx.update(|cx| gpui_kit::ElementId::from(("input", app.view.read(cx).notes.entity_id())));
    cx.update_window(app.window, |_, w, cx| {
        w.click(notes_input.clone(), cx);
        assert_eq!(w.find(notes_input.clone()).focused(), Some(true));
        w.input(draft_304, cx);
        assert_eq!(w.find(notes_input.clone()).value(), Some(draft_304));
    })
    .unwrap();
    let (
        draft_before,
        current_store_notes,
        input_selected,
        input_detail,
        input_tab,
        notes_binding,
        dataset_before,
        request_before,
        epoch_before,
        current_instance,
        old_instance,
        old_revision_before,
        initial_history_match,
        draft_owner_value,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let store = app.owner.state.traffic_store.blocking_lock();
        let current = store
            .hot_records()
            .iter()
            .find(|r| qianlier::model::traffic::record_id(r) == Some(current_id.as_str()))
            .and_then(|r| r.as_proxy())
            .expect("current 304 remains stored");
        let old = store
            .hot_records()
            .iter()
            .find(|r| qianlier::model::traffic::record_id(r) == Some(old_id.as_str()))
            .and_then(|r| r.as_proxy())
            .expect("history 200 remains stored");
        (
            s.notes.read(cx).value().to_string(),
            current.metadata.notes.clone(),
            s.ins.selected.clone(),
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .map(|r| r.id.clone()),
            s.ins.tab,
            s.notes.entity_id(),
            s.ins.dataset,
            s.ins.request,
            s.ins.selection_epoch,
            store.proxy_instance(&current_id),
            store.proxy_instance(&old_id),
            store
                .track_candidate_revision(&old_id)
                .map(|(_, revision)| revision),
            super::super::body_view::history::matches(current, old),
            s.ins
                .annotation_drafts
                .get(
                    s.ins.dataset,
                    &current_id,
                    s.ins.annotation_instance,
                    super::super::annotation_drafts::Field::Notes,
                )
                .map(|draft| draft.text.clone()),
        )
    });
    println!(
        "annotation stage=typed; selected={input_selected}; detail={input_detail:?}; tab={input_tab}; dataset={dataset_before}; request={request_before}; epoch={epoch_before}; notes_binding={notes_binding:?}; current_instance={current_instance:?}; history_instance={old_instance:?}; history_revision={old_revision_before:?}; history_matches={initial_history_match}; editor={draft_before:?}; owner_draft={draft_owner_value:?}; store_304_notes={current_store_notes:?}"
    );
    assert_eq!(draft_before, draft_304);
    assert_ne!(current_store_notes.as_deref(), Some(draft_304));
    let before_generation = store.blocking_lock().generation();
    app.click(cx, "Response");
    app.wait(cx, |s| {
        s.ins.tab == 2
            && s.ins.selected == current_id
            && !s.ins.navigation.loading
            && s.ins.history_report.is_some()
            && s.ins.formatted.previous.as_ref() == Some(&old_id)
    });
    let (
        tab_before,
        response_selected,
        response_detail,
        response_binding,
        response_status,
        history_button_visible,
    ) = cx
        .update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let s = app.view.read(cx);
            let record = s.ins.record.as_ref().and_then(|r| r.as_proxy());
            assert_ne!(w.find("previous-response").disabled(), Some(true));
            (
                s.ins.tab,
                s.ins.selected.clone(),
                record.map(|r| r.id.clone()),
                s.notes.entity_id(),
                record.and_then(|r| r.response.as_ref().map(|x| x.status_code)),
                w.find("previous-response").visible(),
            )
        })
        .unwrap();
    println!(
        "annotation stage=response-before-open; selected={response_selected}; detail={response_detail:?}; tab={tab_before}; notes_binding={response_binding:?}; status={response_status:?}; history_button_visible={history_button_visible}"
    );
    assert_eq!(response_selected, current_id);
    assert_eq!(response_detail.as_deref(), Some(current_id.as_str()));
    assert_eq!(response_status, Some(304));
    assert!(history_button_visible);
    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    let stashed_draft = cx.update(|cx| {
        let s = app.view.read(cx);
        s.ins
            .annotation_drafts
            .get(
                dataset_before,
                &current_id,
                current_instance,
                super::super::annotation_drafts::Field::Notes,
            )
            .map(|draft| draft.text.clone())
    });
    println!(
        "annotation stage=history-started; owner_id={current_id}; instance={current_instance:?}; stashed_draft={stashed_draft:?}; dataset={dataset_before}; request={request_before}; epoch={epoch_before}"
    );
    assert_eq!(stashed_draft.as_deref(), Some(draft_304));
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));

    let update_result = match update {
        Some("notes") => store
            .blocking_lock()
            .update_notes(&old_id, "updated-note-v2".into()),
        Some("tags") => store
            .blocking_lock()
            .update_tags(&old_id, vec!["updated-tag-v2".into()]),
        None => Ok(()),
        Some(other) => panic!("unexpected annotation field {other}"),
    };
    assert!(
        update_result.is_ok(),
        "in-memory annotation update failed: {update_result:?}"
    );
    let (store_generation_after, stored_notes, stored_tags) = {
        let store = store.blocking_lock();
        let candidate = store
            .hot_records()
            .iter()
            .find(|record| qianlier::model::traffic::record_id(record) == Some(old_id.as_str()))
            .and_then(|record| record.as_proxy())
            .expect("candidate remains in memory");
        (
            store.generation(),
            candidate.metadata.notes.clone(),
            candidate.metadata.tags.clone(),
        )
    };
    assert_eq!(store_generation_after, before_generation);
    let fixture_context = app
        .owner
        .fixture_context()
        .expect("UI backend fixture context");
    let (pre_boundaries, pre_constructed) = fixture_context.counts();
    let pre_device_io = fixture_context.device_io_counts();
    let pre_listener_binds = app.owner.listener_bind_hits();
    println!(
        "annotation pre_release_construct={pre_constructed}; blocked={pre_boundaries:?}; device_io={pre_device_io:?}; listener_binds={pre_listener_binds}; store_written=true; generation_preserved=true"
    );
    assert_eq!(pre_constructed, 1);
    assert_eq!(pre_boundaries, [0; 10]);
    assert_eq!(pre_device_io, [0; 3]);
    assert_eq!(pre_listener_binds, 0);
    let (
        delayed_selected,
        delayed_detail,
        delayed_request,
        delayed_epoch,
        delayed_revision,
        delayed_304_draft,
        delayed_history_match,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let store = store.blocking_lock();
        let live_304 = store
            .hot_records()
            .iter()
            .find(|record| qianlier::model::traffic::record_id(record) == Some(current_id.as_str()))
            .and_then(|record| record.as_proxy());
        let live_history = store
            .hot_records()
            .iter()
            .find(|record| qianlier::model::traffic::record_id(record) == Some(old_id.as_str()))
            .and_then(|record| record.as_proxy());
        (
            s.ins.selected.clone(),
            s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .map(|record| record.id.clone()),
            s.ins.request,
            s.ins.selection_epoch,
            store
                .track_candidate_revision(&old_id)
                .map(|(_, revision)| revision),
            s.ins
                .annotation_drafts
                .get(
                    s.ins.dataset,
                    &current_id,
                    current_instance,
                    super::super::annotation_drafts::Field::Notes,
                )
                .map(|draft| draft.text.clone()),
            live_304
                .zip(live_history)
                .is_some_and(|(current, previous)| {
                    super::super::body_view::history::matches(current, previous)
                }),
        )
    });
    println!(
        "annotation stage=before-delayed-callback; update={update:?}; selected={delayed_selected}; detail={delayed_detail:?}; request={delayed_request}; epoch={delayed_epoch}; dataset={store_generation_after}; history_revision={delayed_revision:?}; notes_304_draft={delayed_304_draft:?}; history_matches={delayed_history_match}"
    );
    assert_eq!(delayed_selected, current_id);
    assert_eq!(delayed_detail.as_deref(), Some(current_id.as_str()));
    assert_eq!(delayed_304_draft.as_deref(), Some(draft_304));
    assert!(delayed_history_match);
    if update.is_some() {
        finish_history_reread(&app, cx, &gate);
    } else {
        gate.completion_read_release.notify_one();
        app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    }
    app.wait(cx, |s| {
        s.ins.selected == old_id
            && s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .is_some_and(|record| {
                    record.id == old_id
                        && record.response.as_ref().is_some_and(|response| {
                            response.status_code == 200
                                && response
                                    .body
                                    .as_ref()
                                    .is_some_and(|body| body_text_contains(body, marker))
                        })
                })
    });
    assert!(gate.callback_completed.load(Ordering::SeqCst));
    assert_ui_isolated(&app.owner);
    let (
        selected,
        detail,
        backlink,
        tab,
        notes_editor,
        tags_editor,
        detail_notes,
        detail_tags,
        body,
        history_notes_binding,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s.ins.record.as_ref().and_then(|record| record.as_proxy());
        let body = record
            .and_then(|record| record.response.as_ref())
            .and_then(|response| response.body.as_ref())
            .is_some_and(|body| body_text_contains(body, marker));
        (
            s.ins.selected.clone(),
            record.map(|record| record.id.clone()),
            s.ins.back_to_304.as_ref().map(|origin| origin.id.clone()),
            s.ins.tab,
            s.notes.read(cx).value().to_string(),
            s.tags.read(cx).value().to_string(),
            record.and_then(|record| record.metadata.notes.clone()),
            record.map(|record| record.metadata.tags.clone()),
            body,
            s.notes.entity_id(),
        )
    });
    println!(
        "annotation field={update:?}; store_generation={store_generation_after}; selected={selected}; detail={detail:?}; backlink={backlink:?}; tab={tab}; notes_binding={history_notes_binding:?}; notes_editor={notes_editor:?}; tags_editor={tags_editor:?}; detail_notes={detail_notes:?}; detail_tags={detail_tags:?}; stored_notes={stored_notes:?}; stored_tags={stored_tags:?}; body={body}; callback_ran={}; callback_completed={}; construct_hits={}; blocked={:?}; device_io={:?}; listener_binds={}",
        gate.callback_ran.load(Ordering::SeqCst),
        gate.callback_completed.load(Ordering::SeqCst),
        app.owner
            .fixture_context()
            .expect("UI backend fixture context")
            .counts()
            .1,
        app.owner
            .fixture_context()
            .expect("UI backend fixture context")
            .counts()
            .0,
        app.owner
            .fixture_context()
            .expect("UI backend fixture context")
            .device_io_counts(),
        app.owner.listener_bind_hits()
    );
    assert_eq!(selected, old_id);
    assert_eq!(detail.as_deref(), Some(old_id.as_str()));
    assert_eq!(backlink.as_deref(), Some(current_id.as_str()));
    assert_eq!(tab, tab_before);
    assert!(body);
    assert_eq!(detail_notes, stored_notes);
    assert_eq!(detail_tags, Some(stored_tags));
    match update {
        Some("notes") => assert_eq!(notes_editor, "updated-note-v2"),
        Some("tags") => assert_eq!(tags_editor, "updated-tag-v2"),
        None => assert_eq!(detail_notes, stored_notes),
        _ => unreachable!(),
    }
    let historical_editor = notes_editor.clone();
    app.click(cx, "return-304");
    app.wait(cx, |s| {
        s.ins.selected == current_id && s.ins.back_to_304.is_none()
    });
    let (
        returned_id,
        returned_detail,
        returned_tab,
        returned_editor,
        returned_store_notes,
        old_store_notes,
        returned_notes_binding,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let store = app.owner.state.traffic_store.blocking_lock();
        let old = store
            .hot_records()
            .iter()
            .find(|r| qianlier::model::traffic::record_id(r) == Some(old_id.as_str()))
            .and_then(|r| r.as_proxy())
            .expect("history remains stored");
        let current = store
            .hot_records()
            .iter()
            .find(|r| qianlier::model::traffic::record_id(r) == Some(current_id.as_str()))
            .and_then(|r| r.as_proxy())
            .expect("304 remains stored");
        (
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .map(|r| r.id.clone()),
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .map(|r| r.id.clone()),
            s.ins.tab,
            s.notes.read(cx).value().to_string(),
            current.metadata.notes.clone(),
            old.metadata.notes.clone(),
            s.notes.entity_id(),
        )
    });
    let return_context = app
        .owner
        .fixture_context()
        .expect("UI backend fixture context");
    let (return_boundaries, return_constructed) = return_context.counts();
    let return_device_io = return_context.device_io_counts();
    let return_listener_binds = app.owner.listener_bind_hits();
    println!(
        "annotation return update={update:?}; selected={returned_id:?}; detail={returned_detail:?}; tab={returned_tab}; notes_binding={returned_notes_binding:?}; editor={returned_editor:?}; draft304={draft_304:?}; 304_store={returned_store_notes:?}; 200_store={old_store_notes:?}; historical_editor={historical_editor:?}; construct={return_constructed}; blocked={return_boundaries:?}; io={return_device_io:?}; listener={return_listener_binds}"
    );
    assert_ui_isolated(&app.owner);
    assert_eq!(returned_id.as_deref(), Some(current_id.as_str()));
    assert_eq!(returned_tab, tab_before);
    assert_eq!(
        returned_store_notes.as_deref(),
        current_store_notes.as_deref()
    );
    assert_ne!(old_store_notes.as_deref(), Some(draft_304));
    assert_eq!(returned_editor, draft_304);
}

#[gpui_kit::test]
fn same_generation_notes_only_update_after_second_read_uses_latest_notes(cx: &mut TestAppContext) {
    run_annotation_swap_after_second_read(cx, Some("notes"));
}

#[gpui_kit::test]
fn same_generation_tags_only_update_after_second_read_uses_latest_tags(cx: &mut TestAppContext) {
    run_annotation_swap_after_second_read(cx, Some("tags"));
}

#[gpui_kit::test]
fn same_generation_annotation_no_update_after_second_read_opens_snapshot(cx: &mut TestAppContext) {
    run_annotation_swap_after_second_read(cx, None);
}

#[gpui_kit::test]
fn adopted_previous_response_is_replaced_by_later_generation_refresh(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;

    let old_marker = "adopted-history-before-clear";
    let replacement_marker = "replacement-after-adoption";
    let (app, old_id, current_id, gate, store) = previous_response_barrier_case(cx, old_marker);
    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    let (selected_before_clear, backlink_before_clear, old_body_visible) = cx.update(|cx| {
        let s = app.view.read(cx);
        let body_visible = s
            .ins
            .record
            .as_ref()
            .and_then(|record| record.as_proxy())
            .and_then(|record| record.response.as_ref())
            .and_then(|response| response.body.as_ref())
            .is_some_and(|body| body_text_contains(body, old_marker));
        (
            s.ins.selected.clone(),
            s.ins.back_to_304.as_ref().map(|origin| origin.id.clone()),
            body_visible,
        )
    });
    assert_eq!(selected_before_clear, old_id);
    assert_eq!(backlink_before_clear.as_deref(), Some(current_id.as_str()));
    assert!(old_body_visible);

    store.blocking_lock().clear().expect("clear test store");
    let mut replacement = proxy::mock::create_mock_traffic_records().remove(0);
    replacement.id = old_id.clone();
    replacement.request.uri = "http://replacement-after-adoption.test/object".into();
    replacement.request.host = Some("replacement-after-adoption.test".into());
    replacement.request.path = "/object".into();
    let response = replacement.response.as_mut().expect("replacement response");
    response.body = Some(proxy::BodyRecord::new_text(
        replacement_marker.into(),
        false,
    ));
    response.body_omitted = false;
    response.content_length = Some(replacement_marker.len() as u64);
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(replacement)));
    let generation_after_clear = store.blocking_lock().generation();
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| {
        s.ins.dataset == generation_after_clear
            && s.ins.rows.len() == 1
            && s.ins.selected.is_empty()
    });
    app.click(cx, old_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == old_id
            && s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .and_then(|record| record.response.as_ref())
                .and_then(|response| response.body.as_ref())
                .is_some_and(|body| body_text_contains(body, replacement_marker))
    });
    assert_ui_isolated(&app.owner);
    cx.update(|cx| {
        let s = app.view.read(cx);
        let body = s
            .ins
            .record
            .as_ref()
            .and_then(|record| record.as_proxy())
            .and_then(|record| record.response.as_ref())
            .and_then(|response| response.body.as_ref())
            .expect("replacement body after refresh");
        assert!(body_text_contains(body, replacement_marker));
        assert!(!body_text_contains(body, old_marker));
        assert!(s.ins.back_to_304.is_none());
    });
}

#[gpui_kit::test]
fn stale_previous_callback_is_rejected_before_dataset_refresh_applies(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;

    let app = Harness::new(cx);
    let (mut old, current) = history_records();
    let old_id = old.id.clone();
    let current_id = current.id.clone();
    let stale_marker = "pre-refresh-stale-body";
    let old_response = old.response.as_mut().expect("fixture response");
    old_response.body = Some(proxy::BodyRecord::new_text(stale_marker.into(), false));
    old_response.content_length = Some(stale_marker.len() as u64);
    let store = &app.owner.state.traffic_store;
    for record in [old, current] {
        store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    app.click(cx, current_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == current_id && s.ins.formatted.previous.as_deref() == Some(old_id.as_str())
    });

    let gate = Arc::new(crate::PreviousResponseTestGate::default());
    app.view.update(cx, |s, _| {
        s.previous_response_test_gate = Some(gate.clone())
    });
    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    let (ui_dataset_before, epoch_before, request_before) = cx.update(|cx| {
        let s = app.view.read(cx);
        (s.ins.dataset, s.ins.selection_epoch, s.ins.request)
    });

    let replacement_marker = "post-clear-new-generation-body";
    store.blocking_lock().clear().expect("clear test store");
    let mut replacement = proxy::mock::create_mock_traffic_records().remove(0);
    replacement.id = old_id.clone();
    replacement.request.uri = "http://replacement-generation.test/object".into();
    replacement.request.host = Some("replacement-generation.test".into());
    replacement.request.path = "/object".into();
    let response = replacement.response.as_mut().expect("replacement response");
    response.body = Some(proxy::BodyRecord::new_text(
        replacement_marker.into(),
        false,
    ));
    response.body_omitted = false;
    response.content_length = Some(replacement_marker.len() as u64);
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(replacement)));
    let store_generation_after_replace = store.blocking_lock().generation();
    assert_ne!(store_generation_after_replace, ui_dataset_before);

    // Release while the store is new and the UI still has the previous dataset.
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    assert_ui_isolated(&app.owner);
    let (
        ui_dataset_after_callback,
        epoch_after_callback,
        request_after_callback,
        selected_after_callback,
        detail_id_after_callback,
        lines_after_callback,
        back_after_callback,
        feedback_after_callback,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.ins.dataset,
            s.ins.selection_epoch,
            s.ins.request,
            s.ins.selected.clone(),
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .map(|r| r.id.clone()),
            s.ins.lines.clone(),
            s.ins.back_to_304.as_ref().map(|origin| origin.id.clone()),
            s.notifications.event_count(),
        )
    });
    assert_eq!(ui_dataset_after_callback, ui_dataset_before);
    assert_eq!(epoch_after_callback, epoch_before);
    assert_eq!(request_after_callback, request_before);
    assert_eq!(selected_after_callback, current_id);
    assert_eq!(
        detail_id_after_callback.as_deref(),
        Some(current_id.as_str())
    );
    assert!(
        !lines_after_callback
            .iter()
            .any(|line| line.contains(stale_marker))
    );
    assert!(
        !lines_after_callback
            .iter()
            .any(|line| line.contains(replacement_marker))
    );
    assert!(back_after_callback.is_none());
    cx.update(|cx| {
        let current = app
            .view
            .read(cx)
            .ins
            .record
            .as_ref()
            .and_then(|record| record.as_proxy())
            .expect("selected 304 detail");
        assert_eq!(
            current
                .response
                .as_ref()
                .map(|response| response.status_code),
            Some(304)
        );
        assert!(
            current
                .response
                .as_ref()
                .is_some_and(|response| response.body.is_none())
        );
    });
    let store_generation_at_callback = store.blocking_lock().generation();
    assert_eq!(store_generation_at_callback, store_generation_after_replace);
    println!(
        "store_generation={store_generation_at_callback}; ui_dataset={ui_dataset_after_callback}; selection_epoch={epoch_after_callback}; request={request_after_callback}; callback_ran=true; feedback={feedback_after_callback}"
    );

    // Only now apply the replacement dataset to the UI, then choose the reused ID.
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 1 && s.ins.selected.is_empty());
    let (ui_dataset_after_refresh, epoch_after_refresh) = cx.update(|cx| {
        let s = app.view.read(cx);
        (s.ins.dataset, s.ins.selection_epoch)
    });
    assert_eq!(ui_dataset_after_refresh, store_generation_after_replace);
    println!(
        "post_refresh_store_generation={store_generation_after_replace}; post_refresh_ui_dataset={ui_dataset_after_refresh}; post_refresh_selection_epoch={epoch_after_refresh}"
    );
    app.click(cx, old_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == old_id
            && s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .is_some_and(|r| {
                    r.id == old_id
                        && r.response
                            .as_ref()
                            .and_then(|response| response.body.as_ref())
                            .is_some_and(|body| body_text_contains(body, replacement_marker))
                })
            && s.ins
                .lines
                .iter()
                .any(|line| line.contains(replacement_marker))
    });
    assert_ui_isolated(&app.owner);
    cx.update(|cx| {
        let s = app.view.read(cx);
        let body = s
            .ins
            .record
            .as_ref()
            .and_then(|r| r.as_proxy())
            .and_then(|r| r.response.as_ref())
            .and_then(|response| response.body.as_ref())
            .expect("replacement body");
        assert!(body_text_contains(body, replacement_marker));
        assert!(!body_text_contains(body, stale_marker));
        assert_eq!(s.ins.dataset, store_generation_after_replace);
        assert!(s.ins.back_to_304.is_none());
        assert_eq!(s.notifications.event_count(), feedback_after_callback);
    });
}

fn verify_same_generation_candidate_update(
    cx: &mut TestAppContext,
    mutate_candidate: impl FnOnce(&mut proxy::TrafficRecord),
) {
    let app = Harness::new(cx);
    let (mut old, mut current) = history_records();
    let old_id = old.id.clone();
    let current_id = current.id.clone();
    for record in [&mut old, &mut current] {
        record.request.uri = "http://samegen.test/resource".into();
        record.request.host = Some("samegen.test".into());
        record.request.path = "/resource".into();
        record.metadata.device_id = Some("shared-synthetic-device".into());
    }
    let store = &app.owner.state.traffic_store;
    for record in [old.clone(), current] {
        store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
    }
    app.dispatch(cx, DesktopCommand::Refresh);
    app.wait(cx, |s| s.ins.rows.len() == 2);
    cx.update_window(app.window, |_, w, cx| {
        w.click("traffic-query", cx);
        w.input("samegen.test", cx);
    })
    .unwrap();
    app.wait(cx, |s| s.ins.rows.len() == 2);
    let filter_before = cx.update(|cx| app.view.read(cx).query.read(cx).value().to_string());
    assert_eq!(filter_before, "samegen.test");
    app.click(cx, current_id.clone());
    app.wait(cx, |s| {
        s.ins.selected == current_id && s.ins.formatted.previous.as_deref() == Some(old_id.as_str())
    });
    let (rows_before, selected_ix_before, tab_before, dataset_before) = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.ins
                .rows
                .iter()
                .map(|row| row.id.clone())
                .collect::<Vec<_>>(),
            s.ins.selected_ix,
            s.ins.tab,
            s.ins.dataset,
        )
    });
    assert_eq!(
        rows_before.get(selected_ix_before.unwrap()),
        Some(&current_id)
    );
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        let button = w.find("previous-response");
        assert!(button.visible());
        assert_eq!(
            button.label(),
            Some(
                app.view
                    .read(cx)
                    .t("View earlier 200 response", "查看历史 200 响应")
            )
        );
    })
    .unwrap();

    // `add_traffic_record` replaces an existing hot record with the same ID
    // without advancing generation; no UI refresh is dispatched here.
    let generation_before = store.blocking_lock().generation();
    let mut updated_candidate = old;
    mutate_candidate(&mut updated_candidate);
    store
        .blocking_lock()
        .add_traffic_record(TrafficRecord::Proxy(Box::new(updated_candidate)));
    let (generation_after, stored_candidate) = {
        let store = store.blocking_lock();
        let candidate = store
            .hot_records()
            .iter()
            .find(|record| qianlier::model::traffic::record_id(record) == Some(old_id.as_str()))
            .cloned()
            .expect("same-ID candidate remains in hot store");
        (store.generation(), candidate)
    };
    assert_eq!(generation_before, dataset_before);
    assert_eq!(generation_after, generation_before);
    assert_eq!(
        qianlier::model::traffic::record_id(&stored_candidate),
        Some(old_id.as_str())
    );
    let selected_current = cx.update(|cx| {
        app.view
            .read(cx)
            .ins
            .record
            .as_ref()
            .and_then(|record| record.as_proxy())
            .cloned()
            .expect("selected current 304")
    });
    assert!(!crate::inspector::body_view::history::matches(
        &selected_current,
        stored_candidate.as_proxy().expect("stored 200 candidate"),
    ));

    // The previously rendered, real UI action now loads the changed candidate.
    let feedback_before = cx.update(|cx| app.view.read(cx).notifications.event_count());
    app.click(cx, "previous-response");
    app.wait(cx, |s| {
        s.ins.formatted.previous.is_none() && s.ins.formatted.notice.is_some()
    });
    assert_ui_isolated(&app.owner);
    let after = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.ins.selected.clone(),
            s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .map(|record| record.id.clone()),
            s.ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy())
                .and_then(|record| record.response.as_ref())
                .map(|response| response.status_code),
            s.ins.tab,
            s.ins
                .rows
                .iter()
                .map(|row| row.id.clone())
                .collect::<Vec<_>>(),
            s.ins.selected_ix,
            s.ins.back_to_304.as_ref().map(|origin| origin.id.clone()),
            s.notifications.event_count(),
            s.query.read(cx).value().to_string(),
        )
    });
    assert_eq!(after.0, current_id);
    assert_eq!(after.1.as_deref(), Some(current_id.as_str()));
    assert_eq!(after.2, Some(304));
    assert_eq!(after.3, tab_before);
    assert_eq!(after.4, rows_before);
    assert_eq!(after.5, selected_ix_before);
    assert!(after.6.is_none());
    assert_eq!(after.7, feedback_before);
    assert_eq!(after.8, filter_before);
    cx.update_window(app.window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("previous-response").is_none());
        let hints = w.find_all("previous-response-recovery-hint");
        assert_eq!(hints.len(), 1);
        assert!(hints[0].visible());
        assert_eq!(hints[0].label(), Some(app.view.read(cx).t("No verified earlier response. Disable browser caching and reload to capture the body.", "未找到可确认的历史响应。可禁用浏览器缓存后重新加载，以采集正文。")));
        let viewport = gpui_kit::Bounds { origin: gpui_kit::point(px(0.), px(0.)), size: w.viewport_size() };
        assert!(hints[0].bounds().intersects(&viewport));
    })
    .unwrap();
}

#[gpui_kit::test]
fn same_generation_uri_change_invalidates_visible_history_action(cx: &mut TestAppContext) {
    verify_same_generation_candidate_update(cx, |candidate| {
        candidate.request.uri = "http://samegen.test/changed-uri".into();
    });
}

#[gpui_kit::test]
fn same_generation_source_change_invalidates_visible_history_action(cx: &mut TestAppContext) {
    verify_same_generation_candidate_update(cx, |candidate| {
        candidate.metadata.source = proxy::TrafficSource::Tunnel;
    });
}

#[gpui_kit::test]
fn same_generation_device_change_invalidates_visible_history_action(cx: &mut TestAppContext) {
    verify_same_generation_candidate_update(cx, |candidate| {
        candidate.metadata.device_id = Some("different-synthetic-device".into());
    });
}

#[gpui_kit::test]
fn previous_response_roundtrip_keeps_304_unsaved_notes_draft(cx: &mut TestAppContext) {
    use std::sync::atomic::Ordering;

    let marker = "draft-roundtrip-history-body";
    let draft_304 = "draft-only-for-304-roundtrip";
    let (app, old_id, current_id, gate, store) = previous_response_barrier_case(cx, marker);
    let current_generation = store.blocking_lock().generation();
    app.choose(cx, "request-more", "备注");
    app.wait(cx, |s| s.ins.tab == 7);
    let notes_input =
        cx.update(|cx| gpui_kit::ElementId::from(("input", app.view.read(cx).notes.entity_id())));
    cx.update_window(app.window, |_, w, cx| {
        w.click(notes_input.clone(), cx);
        assert_eq!(w.find(notes_input.clone()).focused(), Some(true));
        w.input(draft_304, cx);
        assert_eq!(w.find(notes_input.clone()).value(), Some(draft_304));
    })
    .unwrap();
    let (
        draft_before,
        notes_304_before,
        notes_200_before,
        tags_200_before,
        input_selected,
        input_detail,
        input_tab,
        input_binding,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let store = app.owner.state.traffic_store.blocking_lock();
        let current = store
            .hot_records()
            .iter()
            .find(|r| qianlier::model::traffic::record_id(r) == Some(current_id.as_str()))
            .and_then(|r| r.as_proxy())
            .expect("current 304 remains stored");
        let old = store
            .hot_records()
            .iter()
            .find(|r| qianlier::model::traffic::record_id(r) == Some(old_id.as_str()))
            .and_then(|r| r.as_proxy())
            .expect("history 200 remains stored");
        (
            s.notes.read(cx).value().to_string(),
            current.metadata.notes.clone(),
            old.metadata.notes.clone(),
            old.metadata.tags.clone(),
            s.ins.selected.clone(),
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .map(|r| r.id.clone()),
            s.ins.tab,
            s.notes.entity_id(),
        )
    });
    let sample_guard = |stage: &str| {
        let fixture_context = app
            .owner
            .fixture_context()
            .expect("UI backend fixture context");
        let (boundaries, constructed) = fixture_context.counts();
        let device_io = fixture_context.device_io_counts();
        let listener_binds = app.owner.listener_bind_hits();
        println!(
            "draft stage={stage}; constructed={constructed}; blocked={boundaries:?}; device_io={device_io:?}; listener_binds={listener_binds}"
        );
        assert_eq!(constructed, 1);
        assert_eq!(boundaries, [0; 10]);
        assert_eq!(device_io, [0; 3]);
        assert_eq!(listener_binds, 0);
    };
    println!(
        "draft stage=after-real-input; selected={input_selected}; detail={input_detail:?}; tab={input_tab}; notes_binding={input_binding:?}; editor={draft_before:?}; store_304={notes_304_before:?}; store_200={notes_200_before:?}; tags_200={tags_200_before:?}"
    );
    sample_guard("after-real-input");
    assert_eq!(draft_before, draft_304);
    assert_ne!(notes_304_before.as_deref(), Some(draft_304));
    let response_tab_before = cx.update(|cx| app.view.read(cx).ins.tab);
    app.click(cx, "Response");
    app.wait(cx, |s| {
        s.ins.tab == 2
            && s.ins.selected == current_id
            && !s.ins.navigation.loading
            && s.ins.history_report.is_some()
            && s.ins.formatted.previous.as_ref() == Some(&old_id)
    });
    let (
        response_selected,
        response_detail,
        response_status,
        button_visible,
        response_notes_binding,
    ) = cx
        .update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let s = app.view.read(cx);
            let record = s.ins.record.as_ref().and_then(|r| r.as_proxy());
            assert_ne!(w.find("previous-response").disabled(), Some(true));
            (
                s.ins.selected.clone(),
                record.map(|r| r.id.clone()),
                record.and_then(|r| r.response.as_ref().map(|x| x.status_code)),
                w.find("previous-response").visible(),
                s.notes.entity_id(),
            )
        })
        .unwrap();
    println!(
        "draft stage=response-tab; prior_tab={response_tab_before}; selected={response_selected}; detail={response_detail:?}; tab=2; notes_binding={response_notes_binding:?}; status={response_status:?}; button_visible={button_visible}"
    );
    sample_guard("response-button-visible");
    assert_eq!(response_tab_before, 7);
    assert_eq!(response_selected, current_id);
    assert_eq!(response_detail.as_deref(), Some(current_id.as_str()));
    assert_eq!(response_status, Some(304));
    assert!(button_visible);

    app.click(cx, "previous-response");
    app.wait(cx, |_| gate.started.load(Ordering::SeqCst));
    gate.release.notify_one();
    app.wait(cx, |_| gate.completion_read_started.load(Ordering::SeqCst));
    let generation_read = gate.completion_read_generation.load(Ordering::SeqCst);
    gate.completion_read_release.notify_one();
    app.wait(cx, |_| gate.callback_completed.load(Ordering::SeqCst));
    let (
        selected_200,
        detail_200,
        status_200,
        back_link_200,
        old_body_visible,
        detail_notes_200,
        detail_tags_200,
        history_notes_binding,
        history_editor,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let record = s.ins.record.as_ref().and_then(|r| r.as_proxy());
        let body_visible = record
            .and_then(|r| r.response.as_ref())
            .and_then(|r| r.body.as_ref())
            .is_some_and(|body| body_text_contains(body, marker));
        (
            s.ins.selected.clone(),
            record.map(|r| r.id.clone()),
            record.and_then(|r| r.response.as_ref().map(|r| r.status_code)),
            s.ins.back_to_304.as_ref().map(|origin| origin.id.clone()),
            body_visible,
            record.and_then(|r| r.metadata.notes.clone()),
            record.map(|r| r.metadata.tags.clone()),
            s.notes.entity_id(),
            s.notes.read(cx).value().to_string(),
        )
    });
    println!(
        "draft stage=history-loaded; generation={current_generation}; generation_read={generation_read}; selected={selected_200}; detail={detail_200:?}; status={status_200:?}; backlink={back_link_200:?}; body={old_body_visible}; notes={detail_notes_200:?}; tags={detail_tags_200:?}; notes_binding={history_notes_binding:?}; editor={history_editor:?}; callback_ran={}; callback_completed={}",
        gate.callback_ran.load(Ordering::SeqCst),
        gate.callback_completed.load(Ordering::SeqCst)
    );
    sample_guard("history-loaded");
    assert!(gate.callback_ran.load(Ordering::SeqCst));
    assert!(gate.callback_completed.load(Ordering::SeqCst));
    assert_eq!(generation_read, current_generation);
    assert_eq!(selected_200, old_id);
    assert_eq!(detail_200.as_deref(), Some(old_id.as_str()));
    assert_eq!(status_200, Some(200));
    assert_eq!(back_link_200.as_deref(), Some(current_id.as_str()));
    assert!(old_body_visible);
    assert_eq!(detail_notes_200, notes_200_before);
    assert_eq!(detail_tags_200, Some(tags_200_before));

    app.choose(cx, "request-more", "备注");
    app.wait(cx, |s| s.ins.tab == 7);
    let (
        historical_notes_editor,
        historical_notes_binding,
        historical_selected,
        historical_detail,
        historical_tab,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.notes.read(cx).value().to_string(),
            s.notes.entity_id(),
            s.ins.selected.clone(),
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .map(|r| r.id.clone()),
            s.ins.tab,
        )
    });
    println!(
        "draft stage=historical-notes-tab; selected={historical_selected}; detail={historical_detail:?}; tab={historical_tab}; notes_binding={historical_notes_binding:?}; editor={historical_notes_editor:?}; history_store_notes={detail_notes_200:?}"
    );
    sample_guard("historical-notes-tab");
    assert_eq!(
        historical_notes_editor,
        detail_notes_200.clone().unwrap_or_default()
    );
    assert_ne!(historical_notes_editor, draft_304);
    app.click(cx, "Response");
    app.wait(cx, |s| s.ins.tab == 2);
    let return_button_visible = cx
        .update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            w.find("return-304").visible()
        })
        .unwrap();
    assert!(return_button_visible);
    app.click(cx, "return-304");
    app.wait(cx, |s| {
        s.ins.selected == current_id
            && s.ins.back_to_304.is_none()
            && s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .is_some_and(|r| {
                    r.id == current_id && r.response.as_ref().is_some_and(|x| x.status_code == 304)
                })
    });
    let (
        returned_id,
        returned_detail,
        returned_tab,
        notes_304_after,
        notes_200_after,
        returned_binding,
        returned_editor,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        let store = app.owner.state.traffic_store.blocking_lock();
        let current = store
            .hot_records()
            .iter()
            .find(|r| qianlier::model::traffic::record_id(r) == Some(current_id.as_str()))
            .and_then(|r| r.as_proxy())
            .expect("304 remains stored");
        let old = store
            .hot_records()
            .iter()
            .find(|r| qianlier::model::traffic::record_id(r) == Some(old_id.as_str()))
            .and_then(|r| r.as_proxy())
            .expect("history remains stored");
        (
            s.ins.selected.clone(),
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .map(|r| r.id.clone()),
            s.ins.tab,
            current.metadata.notes.clone(),
            old.metadata.notes.clone(),
            s.notes.entity_id(),
            s.notes.read(cx).value().to_string(),
        )
    });
    println!(
        "draft stage=returned-before-notes-tab; selected={returned_id}; detail={returned_detail:?}; tab={returned_tab}; notes_binding={returned_binding:?}; editor={returned_editor:?}; 304_store={notes_304_after:?}; 200_store={notes_200_after:?}; saved=false"
    );
    sample_guard("returned-before-notes-tab");
    assert_eq!(returned_id, current_id);
    assert_eq!(returned_tab, 2);
    assert_eq!(notes_304_after, notes_304_before);
    assert_eq!(notes_200_after, notes_200_before);

    app.choose(cx, "request-more", "备注");
    app.wait(cx, |s| s.ins.tab == 7);
    let (
        returned_notes_editor,
        returned_notes_binding,
        returned_notes_selected,
        returned_notes_detail,
        returned_notes_tab,
    ) = cx.update(|cx| {
        let s = app.view.read(cx);
        (
            s.notes.read(cx).value().to_string(),
            s.notes.entity_id(),
            s.ins.selected.clone(),
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .map(|r| r.id.clone()),
            s.ins.tab,
        )
    });
    println!(
        "draft stage=returned-notes-tab; selected={returned_notes_selected}; detail={returned_notes_detail:?}; tab={returned_notes_tab}; notes_binding={returned_notes_binding:?}; editor={returned_notes_editor:?}; expected={draft_304:?}; store_304={notes_304_after:?}; store_200={notes_200_after:?}"
    );
    sample_guard("returned-notes-tab");
    assert_eq!(returned_notes_editor, draft_304);
    assert_ne!(notes_304_after.as_deref(), Some(draft_304));
}
