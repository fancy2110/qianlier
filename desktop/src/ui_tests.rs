use gpui_kit::{AppContext, TestAppContext, component::Root, px, size, test::TestWindowExt};
use qianlier::{Backend, settings::DaoSettings};
use std::sync::Arc;

pub(crate) fn choose_menu_item(
    w: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
    trigger: &'static str,
    label: &str,
) {
    w.click(trigger, cx);
    let mut menu = w.within("popup-menu");
    let item = menu.find_by_label(label);
    assert!(item.visible(), "{label}");
    menu.click(item.path().last().unwrap().clone(), cx);
}

#[gpui_kit::test]
fn mounted_workspace_switches_locale_and_edits_chinese(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let backend = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
    cx.update(gpui_kit::init);
    for (width, height) in [(480., 320.), (880., 540.), (1220., 790.), (1280., 720.)] {
        let mut workspace = None;
        let handle = cx.open_window(size(px(width), px(height)), |w, cx| {
            let view = super::mount(
                backend.clone(),
                runtime.handle().clone(),
                DaoSettings::default(),
                w,
                cx,
            );
            view.update(cx, |s, _| s.pages.capture.hold_enumeration());
            workspace = Some(view.clone());
            Root::new(view, w, cx)
        });
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            let field = w.find("traffic-query");
            assert!(field.visible() && field.bounds().size.width > px(60.));
            w.click("traffic-query", cx);
            w.input("测试中文", cx);
            assert_eq!(w.find("traffic-query").value(), Some("测试中文"));
            w.click("locale", cx);
            choose_menu_item(w, cx, "sessions-more", "Group by host");
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, w, cx| {
            w.render_frame(cx);
            w.click("sessions-more", cx);
            assert_eq!(
                w.within("popup-menu")
                    .find_by_label("Group by host")
                    .checked(),
                Some(true)
            );
            w.press("escape", cx);
            for (route, id, _) in super::ROUTES.into_iter().cycle().skip(1).take(7) {
                let nav = w.find(id);
                assert!(
                    nav.visible()
                        && nav.bounds().right() <= px(width)
                        && nav.bounds().bottom() <= px(height),
                    "{id} at {width}: {:?}",
                    nav.bounds()
                );
                w.click(id, cx);
                let status = w.find("service-status");
                let indicator = if route == super::Route::Proxy
                    && w.viewport_size().width < w.rem_size() * 44.
                {
                    assert!(status.label().unwrap().contains("Idle"));
                    let run = w.find("run");
                    assert_eq!(run.label(), Some("Start"));
                    run
                } else {
                    status
                };
                assert!(
                    indicator.visible() && indicator.bounds().bottom() <= px(height),
                    "{id} {width} {:?}",
                    indicator.bounds()
                );
                assert_eq!(workspace.as_ref().unwrap().read(cx).route, route);
            }
        })
        .unwrap();
        cx.update(|cx| {
            let view = workspace.as_ref().unwrap().read(cx);
            assert!(!view.chinese);
            assert_eq!(view.query.read(cx).value(), "测试中文");
        });
    }
}

#[test]
fn shared_clear_invalidates_views() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let backend = Backend::for_ui_tests();
        let revision = backend.revision.clone();
        backend.state.traffic_store.lock().await.load_mock_data();
        backend.clear_traffic().await.unwrap();
        assert!(revision.has_changed().unwrap());
        assert!(backend.state.traffic_store.lock().await.is_empty());
    });
}

#[cfg(test)]
mod round_trip {
    use qianlier::{
        Backend,
        commands::traffic::{export_traffic_har, import_traffic_har},
        model::traffic::{RawTraffic, TrafficRecord, TrafficStore},
    };
    fn packet(byte: u8) -> TrafficRecord {
        TrafficRecord::Capture(RawTraffic {
            timestamp: 42,
            source: "local".into(),
            destination: "example.test".into(),
            protocol: "UDP".into(),
            raw_bytes: vec![byte],
            size: 1,
            captured_length: 1,
            metadata: Default::default(),
            truncated: false,
            layers: vec![],
        })
    }
    #[tokio::test]
    async fn annotations_and_har_preserve_hot_and_spilled_proxy_records() {
        let backend = Backend::for_ui_tests();
        let dir = tempfile::tempdir().unwrap();
        let mut store = TrafficStore::new_in(dir.path(), false, true);
        let mut fixtures = proxy::mock::create_mock_traffic_records().into_iter();
        let first = fixtures.next().unwrap();
        let first_id = first.id.clone();
        let second = fixtures.next().unwrap();
        let second_id = second.id.clone();
        store.add_traffic_record(TrafficRecord::Proxy(Box::new(first)));
        store.update_notes(&first_id, "hot".into()).unwrap();
        store.update_tags(&first_id, vec!["alpha".into()]).unwrap();
        for _ in 0..5000 {
            store.add_traffic_record(packet(1));
        }
        let capture = store.list_records()[0].id.clone();
        assert!(store.update_tags(&capture, vec!["x".into()]).is_err());
        assert!(store.update_notes(&capture, "x".into()).is_err());
        assert_eq!(store.cold_summaries()[0].id, first_id);
        let record = store.get_by_id(&first_id).unwrap();
        let hot = &record.as_proxy().unwrap().metadata;
        assert_eq!(hot.notes.as_deref(), Some("hot"));
        assert_eq!(hot.tags, ["alpha"]);
        store.update_tags(&first_id, vec!["beta".into()]).unwrap();
        store.update_notes(&first_id, "cold".into()).unwrap();
        let record = store.get_by_id(&first_id).unwrap();
        let cold = &record.as_proxy().unwrap().metadata;
        assert_eq!(cold.tags, ["beta"]);
        assert_eq!(cold.notes.as_deref(), Some("cold"));
        store.update_notes(&first_id, String::new()).unwrap();
        store.update_tags(&first_id, vec![]).unwrap();
        let record = store.get_by_id(&first_id).unwrap();
        let cleared = &record.as_proxy().unwrap().metadata;
        assert!(cleared.notes.is_none() && cleared.tags.is_empty());
        store.add_traffic_record(TrafficRecord::Proxy(Box::new(second)));
        *backend.state.traffic_store.lock().await = store;
        let all = export_traffic_har(&backend.state, None).await.unwrap();
        let hot: serde_json::Value = serde_json::from_str(&all).unwrap();
        assert_eq!(hot["log"]["version"], "1.2");
        assert_eq!(hot["log"]["entries"].as_array().unwrap().len(), 1);
        let selected = export_traffic_har(
            &backend.state,
            Some(vec![first_id.clone(), second_id, capture]),
        )
        .await
        .unwrap();
        let entries: serde_json::Value = serde_json::from_str(&selected).unwrap();
        assert_eq!(entries["log"]["entries"].as_array().unwrap().len(), 2);
        backend.clear_traffic().await.unwrap();
        assert!(
            backend
                .state
                .traffic_store
                .lock()
                .await
                .update_tags(&first_id, vec![])
                .is_err()
        );
        assert!(
            import_traffic_har(&backend.state, "broken".into())
                .await
                .is_err()
        );
        assert!(backend.state.traffic_store.lock().await.is_empty());
        assert_eq!(
            import_traffic_har(&backend.state, selected).await.unwrap(),
            2
        );
        let again = export_traffic_har(&backend.state, None).await.unwrap();
        let reexport: serde_json::Value = serde_json::from_str(&again).unwrap();
        for item in entries["log"]["entries"].as_array().unwrap() {
            let round_trip = reexport["log"]["entries"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["request"]["url"] == item["request"]["url"])
                .unwrap();
            assert_eq!(
                item["response"]["content"]["text"],
                round_trip["response"]["content"]["text"]
            );
        }
    }

    #[test]
    fn persisted_annotations_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = TrafficStore::new_in(dir.path(), true, false);
        let first = proxy::mock::create_mock_traffic_records().remove(0);
        let id = first.id.clone();
        store.add_traffic_record(TrafficRecord::Proxy(Box::new(first)));
        store.update_tags(&id, vec!["stable".into()]).unwrap();
        store.update_notes(&id, "review".into()).unwrap();
        drop(store);
        let reopened = TrafficStore::new_in(dir.path(), true, false);
        let r = reopened.get_by_id(&id).unwrap();
        let m = &r.as_proxy().unwrap().metadata;
        assert_eq!(m.tags, ["stable"]);
        assert_eq!(m.notes.as_deref(), Some("review"));
    }
}

#[gpui_kit::test]
fn run_button_keeps_geometry_and_action_during_late_completion(cx: &mut TestAppContext) {
    use super::{RunAction, proxy_error::ProxyFailure};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let backend = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
    cx.update(gpui_kit::init);
    for (width, height) in [(480., 320.), (880., 540.), (1024., 640.), (1220., 790.)] {
        let mut view = None;
        let window = cx.open_window(size(px(width), px(height)), |w, cx| {
            let workspace = super::mount(
                backend.clone(),
                runtime.handle().clone(),
                DaoSettings::default(),
                w,
                cx,
            );
            view = Some(workspace.clone());
            Root::new(workspace, w, cx)
        });
        let view = view.unwrap();
        cx.update_window(window.into(), |_, w, cx| {
            cx.set_reduce_motion(width == 480.);
            w.render_frame(cx);
            let frames = |w: &gpui_kit::Window| {
                ["run", "run-slot", "system-proxy", "github"].map(|id| w.find(id).bounds())
            };
            let expected = frames(w);
            assert_eq!(expected[0].size, size(px(32.), px(32.)));
            assert_eq!(expected[1].size, size(px(24.), px(24.)));
            assert_eq!(expected[2].size, expected[0].size);
            assert_eq!(expected[0].center(), expected[1].center());
            w.hover("run", cx);
            w.focus(&view.read(cx).menu_focus.run.clone(), cx);
            w.press("shift-tab", cx);
            w.render_frame(cx);
            assert!(view.read(cx).menu_focus.system_proxy.is_focused(w));
            assert!(w.find("system-proxy-hint").visible());
            assert_eq!(w.find("system-proxy").disabled(), Some(true));
            w.press("enter", cx);
            assert!(!view.read(cx).system_confirming());
            w.press("tab", cx);
            w.render_frame(cx);
            assert!(w.find("run-hint").visible());
            for (status, pending, label) in [
                ("Idle", None, "开始"),
                ("Starting", Some(RunAction::Start), "正在启动…"),
                ("Running", Some(RunAction::Start), "正在启动…"),
                ("Running", None, "停止"),
                ("Stopping", Some(RunAction::Stop), "正在停止…"),
                ("Idle", Some(RunAction::Stop), "正在停止…"),
                ("Failed", None, "开始"),
            ] {
                view.update(cx, |s, cx| {
                    s.status = status.into();
                    s.proxy_pending = pending;
                    cx.notify();
                });
                w.render_frame(cx);
                assert_eq!(frames(w), expected);
                assert_eq!(w.find("run").label(), Some(label));
                assert!(view.read(cx).menu_focus.run.is_focused(w));
                assert_eq!(w.find("run").disabled() == Some(true), pending.is_some());
            }
            view.update(cx, |s, cx| {
                use qianlier::commands::proxy::{ListenerFailure, ProxyStartError};
                s.proxy_failure(
                    ProxyFailure::Start(ProxyStartError {
                        message: "Synthetic bind error".into(),
                        listener: Some(ListenerFailure {
                            address: ([127, 0, 0, 1], 8080).into(),
                            kind: std::io::ErrorKind::PermissionDenied,
                            reason: "Permission denied".into(),
                        }),
                    }),
                    w,
                    cx,
                );
            });
            w.render_frame(cx);
            assert!(
                w.find("notifications")
                    .label()
                    .unwrap()
                    .contains("1 条未读")
            );
            w.hover("notifications", cx);
            w.render_frame(cx);
            w.click("notifications", cx);
            assert!(
                w.try_find("proxy-retry").is_some_and(|e| e.visible()),
                "retry at {width}, panel open {}",
                view.read(cx).notifications.open
            );
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(!view.read(cx).notifications.open);
            assert_eq!(w.find("notifications").focused(), Some(true));
            assert_eq!(frames(w), expected);
            assert!(w.find("notifications").label().unwrap().contains("未恢复"));
            w.click("notifications", cx);
            w.render_frame(cx);
            assert!(view.read(cx).notifications.open);
            assert!(w.find("proxy-retry").visible());
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(!view.read(cx).notifications.open);
            view.update(cx, |s, cx| {
                s.status = "Running".into();
                s.running = Some(super::events::Running {
                    mode: qianlier::settings::NetworkMode::Proxy,
                    ports: Some((58035, 58036)),
                });
                s.dropped = 87;
                s.pending.last_timeout = Some(std::time::Instant::now());
                s.resolve(super::Fault::Start, w, cx);
                s.publish(
                    super::Issue::new(super::Fault::Stop, "代理停止失败 · 58035"),
                    w,
                    cx,
                );
            });
            w.render_frame(cx);
            let address = w.find("listener-state").bounds();
            let services = w.find("system-service").bounds();
            assert!(address.size.width >= px(125.), "{address:?} {services:?}");
            assert!(address.right() <= services.left());
            assert!(services.right() <= px(width));
            w.click("notifications", cx);
            w.render_frame(cx);
            assert!(
                w.find(("proxy-diagnostics", super::Fault::Stop as usize))
                    .visible()
            );
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(!view.read(cx).notifications.open);
            assert_eq!(w.find("notifications").focused(), Some(true));
            assert!(w.find("notifications").label().unwrap().contains("58035"));
            assert_eq!(frames(w), expected);
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn title_bar_keeps_global_proxy_controls_on_every_route(cx: &mut TestAppContext) {
    use super::{Route, RunAction};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let backend = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
    cx.update(gpui_kit::init);
    for (width, height) in [
        (480., 320.),
        (640., 480.),
        (880., 540.),
        (1280., 360.),
        (1220., 790.),
    ] {
        let mut workspace = None;
        let handle = cx.open_window(size(px(width), px(height)), |w, cx| {
            let view = super::mount(
                backend.clone(),
                runtime.handle().clone(),
                DaoSettings::default(),
                w,
                cx,
            );
            view.update(cx, |s, cx| {
                s.pages.capture.hold_enumeration();
                s.chinese = false;
                cx.notify();
            });
            workspace = Some(view.clone());
            Root::new(view, w, cx)
        });
        let view = workspace.unwrap();
        cx.update_window(handle.into(), |_, w, cx| {
            cx.set_reduce_motion(true);
            w.render_frame(cx);
            let compact = w.viewport_size().width < w.rem_size() * 45.;
            let short = w.viewport_size().height <= w.rem_size() * 24.;
            let title_h = if compact || short { 38. } else { 44. };
            for (route, id, _) in super::ROUTES {
                w.click(id, cx);
                w.render_frame(cx);
                assert_eq!(view.read(cx).route, route);
                let brand = w.find("title-brand").bounds();
                let controls = w.find("title-controls").bounds();
                assert!(
                    brand.right() <= controls.left() && brand.size.width >= px(72.),
                    "{id} at {width}x{height}: brand {brand:?} controls {controls:?}"
                );
                assert!(
                    controls.right() <= px(width)
                        && controls.top() >= px(0.)
                        && controls.bottom() <= px(title_h),
                    "{id} at {width}x{height}: controls {controls:?} title {title_h}"
                );
                for control in [
                    "system-proxy",
                    "run",
                    "github",
                    "locale",
                    "theme",
                    "notifications",
                ] {
                    let bounds = w.find(control).bounds();
                    assert!(
                        w.find(control).visible()
                            && bounds.right() <= px(width)
                            && bounds.left() >= controls.left()
                            && bounds.bottom() <= px(title_h),
                        "{control} on {id} at {width}x{height}: {bounds:?}"
                    );
                }
                let order = [
                    "system-proxy",
                    "run",
                    "github",
                    "locale",
                    "theme",
                    "notifications",
                ];
                for pair in order.windows(2) {
                    let before = w.find(pair[0]).bounds();
                    let after = w.find(pair[1]).bounds();
                    assert!(
                        before.right() <= after.left(),
                        "{id} at {width}x{height}: {pair:?} {before:?} {after:?}"
                    );
                }
                assert_eq!(w.find("run").bounds().size, size(px(32.), px(32.)));
                assert_eq!(
                    w.find("system-proxy").bounds().size,
                    w.find("run").bounds().size
                );
                if route == Route::Capture {
                    assert!(w.find("capture-run").visible());
                } else {
                    assert!(w.try_find("capture-run").is_none());
                }
                for (status, pending, proxy_label, other_label) in [
                    ("Idle", None, "Start", "Start proxy"),
                    ("Starting", Some(RunAction::Start), "Starting…", "Starting…"),
                    ("Running", Some(RunAction::Start), "Starting…", "Starting…"),
                    ("Running", None, "Stop", "Stop proxy"),
                    ("Stopping", Some(RunAction::Stop), "Stopping…", "Stopping…"),
                    ("Idle", Some(RunAction::Stop), "Stopping…", "Stopping…"),
                    ("Failed", None, "Start", "Start proxy"),
                ] {
                    view.update(cx, |s, cx| {
                        s.status = status.into();
                        s.proxy_pending = pending;
                        s.running = None;
                        cx.notify();
                    });
                    w.render_frame(cx);
                    let expected = if route == Route::Proxy {
                        proxy_label
                    } else {
                        other_label
                    };
                    let run = w.find("run");
                    assert_eq!(run.label(), Some(expected), "{id} {status} {pending:?}");
                    let disabled = pending.is_some() || matches!(status, "Starting" | "Stopping");
                    assert_eq!(
                        run.disabled() == Some(true),
                        disabled,
                        "{id} {status} {pending:?}"
                    );
                    let brand = w.find("title-brand").bounds();
                    let controls = w.find("title-controls").bounds();
                    assert!(
                        brand.right() <= controls.left() && controls.right() <= px(width),
                        "{id} {status} at {width}x{height}: brand {brand:?} controls {controls:?}"
                    );
                    if route == Route::Capture {
                        let capture = w.find("capture-run");
                        let busy = pending.is_some() || matches!(status, "Starting" | "Stopping");
                        let capture_stop = match pending {
                            Some(action) => action == RunAction::Stop,
                            None => !busy && matches!(status, "Running" | "Stopping"),
                        };
                        let capture_label = match (capture_stop, busy) {
                            (false, true) => "Starting…",
                            (true, true) => "Stopping…",
                            (true, false) => "Stop capture",
                            (false, false) => "Start capture",
                        };
                        assert_eq!(
                            capture.label(),
                            Some(capture_label),
                            "{id} {status} {pending:?}"
                        );
                        assert_eq!(
                            capture.disabled() == Some(true),
                            busy || status != "Running",
                            "{id} {status} {pending:?}"
                        );
                        if pending.is_none() && !matches!(status, "Starting" | "Stopping") {
                            assert_ne!(run.label(), capture.label());
                        }
                    }
                }
                view.update(cx, |s, cx| {
                    s.status = "Idle".into();
                    s.proxy_pending = None;
                    s.running = None;
                    cx.notify();
                });
                w.render_frame(cx);
                if route == Route::Devices {
                    view.update(cx, |s, cx| {
                        s.chinese = true;
                        cx.notify();
                    });
                    w.render_frame(cx);
                    assert_eq!(w.find("run").label(), Some("启动代理"));
                    view.update(cx, |s, cx| {
                        s.chinese = false;
                        cx.notify();
                    });
                    w.render_frame(cx);
                }
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
fn selected_tokens_stay_neutral_in_light_and_dark_themes(cx: &mut TestAppContext) {
    use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};
    cx.update(gpui_kit::init);
    cx.update(super::ui::install);
    // HSL saturation spikes near white even for near-gray tints; chroma keeps
    // the perceived color distance comparable between light and dark themes.
    let chroma = |c: gpui_kit::Hsla| c.s * (1. - (2. * c.l - 1.).abs());
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        cx.update(|cx| {
            Theme::change(mode, None, cx);
            let t = cx.theme();
            assert_eq!(t.is_dark(), matches!(mode, ThemeMode::Dark));
            // Selection surfaces read as neutral gray: no blue-tinted highlight
            // or blue selected-state border. Hover and selected+press stay
            // distinguishable through luminance.
            for (name, color) in [
                ("accent", t.accent),
                ("secondary", t.secondary),
                ("secondary_active", t.secondary_active),
                ("list_hover", t.list_hover),
                ("list_active", t.list_active),
                ("sidebar_accent", t.sidebar_accent),
                ("tab_active", t.tab_active),
            ] {
                assert!(
                    chroma(color) < 0.07,
                    "{name} should be neutral in {mode:?}: {color:?}"
                );
                assert_ne!(
                    color, t.primary,
                    "{name} should not use primary in {mode:?}"
                );
                assert_ne!(color, t.info, "{name} should not use info in {mode:?}");
            }
            assert_eq!(t.list_active_border, t.border, "{mode:?}");
            // Kit clamps list/table selection to 20% opacity; verify the blend
            // stays neutral and visibly separates from the list surface.
            assert!(
                t.list_active.a > 0.15 && t.list_active.a <= 0.2,
                "{mode:?}: {:?}",
                t.list_active
            );
            let blended =
                t.list_active.l * t.list_active.a + t.background.l * (1. - t.list_active.a);
            assert!(
                (blended - t.background.l).abs() > 0.03,
                "{mode:?}: selection {} vs surface {}",
                blended,
                t.background.l
            );
            assert_eq!(t.sidebar_accent, t.secondary, "{mode:?}");
            assert_eq!(t.sidebar_accent_foreground, t.foreground, "{mode:?}");
            assert_eq!(t.tab_active, t.secondary, "{mode:?}");
            assert_eq!(t.tab_active_foreground, t.foreground, "{mode:?}");
            assert_eq!(t.accent_foreground, t.foreground, "{mode:?}");
            assert_ne!(t.accent, t.secondary, "{mode:?}");
            assert_ne!(t.secondary, t.secondary_active, "{mode:?}");
            // Primary actions, links and focus rings keep their blue accent.
            assert!(t.ring.s > 0.4, "focus ring stays blue in {mode:?}");
            assert!(t.primary.s > 0.4, "primary stays blue in {mode:?}");
        });
    }
}
