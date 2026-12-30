use super::*;
use gpui_kit::{AppContext, TestAppContext, WindowOptions, px, size, test::TestWindowExt};
use qianlier::{Backend, model::traffic::TrafficRecord, settings::DaoSettings};
use qianlier_desktop::{DesktopCommand::*, Locale, Route};
use std::{cell::RefCell, rc::Rc};

#[test]
fn lock_contention_and_relaunch() {
    let dir = tempfile::tempdir().unwrap();
    let guard = lock_in(dir.path()).unwrap().unwrap();
    assert!(lock_in(dir.path()).unwrap().is_none());
    drop(guard);
    assert!(lock_in(dir.path()).unwrap().is_some());
    assert!(lock_in(&dir.path().join("desktop.lock")).is_err());
}

#[test]
fn reveal_only_local_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("中文 导出.har");
    fs::write(&file, "<script>nothing()</script>").unwrap();
    assert!(valid_target(&file, false));
    assert!(!valid_target(&file, true));
    assert!(valid_target(dir.path(), true));
    assert!(!valid_target(dir.path(), false));
    for invalid in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "../x",
        "https://example.invalid",
    ] {
        assert!(!valid_target(Path::new(invalid), false));
    }
    #[cfg(unix)]
    {
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&file, &alias).unwrap();
        assert!(!valid_target(&alias, false));
    }
}

#[test]
fn running_allows_stop_even_on_capture_and_transitions_disable_both() {
    for (status, start, stop) in [
        ("Idle", true, false),
        ("Starting", false, false),
        ("Running", false, true),
        ("Stopping", false, false),
        ("Failed(\"device\")", true, false),
    ] {
        let state = menu::State::new(Locale::ZhCn, Route::Capture, status, true, false);
        assert_eq!(state.enabled(Intent::Dispatch(Start)), start);
        assert_eq!(state.enabled(Intent::Dispatch(Stop)), stop);
        assert!(!state.enabled(Intent::RevealExport));
        let blocked = menu::State::new(Locale::ZhCn, Route::Capture, status, false, false);
        assert!(!blocked.enabled(Intent::Dispatch(Start)));
        assert!(!blocked.enabled(Intent::Dispatch(Stop)));
    }
}

#[gpui_kit::test]
fn ten_shortcuts_dispatch_once_each(cx: &mut TestAppContext) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let log = events.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        menu::bind(cx);
        let keys = cx.key_bindings();
        for action in [
            Clear,
            ExportHar,
            Start,
            Stop,
            Navigate(Route::Proxy),
            Navigate(Route::Capture),
            Search,
            ToggleTree,
            ClearSearch,
            ReplaySelected,
        ] {
            assert_eq!(
                keys.borrow()
                    .bindings_for_action(&Intent::Dispatch(action))
                    .count(),
                1
            );
        }
        assert_eq!(
            keys.borrow()
                .bindings_for_action(&crate::QuitInspector)
                .count(),
            0
        );
        assert_eq!(
            keys.borrow()
                .bindings_for_action(&crate::CloseInspector)
                .count(),
            0
        );
        cx.on_action(move |intent: &Intent, _| log.borrow_mut().push(*intent));
    });
    let w = cx.add_empty_window();
    w.simulate_keystrokes("secondary-l secondary-s secondary-enter secondary-. secondary-1 secondary-2 secondary-f secondary-t secondary-k secondary-r");
    assert_eq!(
        events.borrow().as_slice(),
        [
            Clear,
            ExportHar,
            Start,
            Stop,
            Navigate(Route::Proxy),
            Navigate(Route::Capture),
            Search,
            ToggleTree,
            ClearSearch,
            ReplaySelected,
        ]
        .map(Intent::Dispatch)
    );
}

#[gpui_kit::test]
async fn workspace_dialog_cancellation_clipboard_and_window_lifetime(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bounds.json");
    // Keep Tokio completions on the GPUI test scheduler's thread.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let backend = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
    let opening = cx.update(|cx| {
        gpui_kit::init(cx);
        let opts = placement::restore(path.clone(), WindowOptions::default(), cx);
        let owner = backend.clone();
        let handle = runtime.handle().clone();
        gpui_kit::open_window(opts, cx, move |w, cx| {
            qianlier_desktop::mount(owner, handle, DaoSettings::default(), w, cx)
        })
    });
    let (window, view) = opening.await.unwrap();
    cx.update(|cx| {
        install(
            window,
            view.clone(),
            backend.clone(),
            runtime.handle().clone(),
            cx,
        );
    });
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
    })
    .unwrap();
    cx.simulate_keystrokes(window, "secondary-f");
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("traffic-query").focused(), Some(true));
        w.input("测试 文字", cx);
    })
    .unwrap();
    cx.simulate_keystrokes(window, "secondary-a secondary-c");
    assert_eq!(
        cx.read_from_clipboard().unwrap().text().as_deref(),
        Some("测试 文字")
    );
    cx.simulate_keystrokes(window, "secondary-k");
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("traffic-query").value(), Some(""));
    })
    .unwrap();
    let mut records = proxy::mock::create_mock_traffic_records();
    for (record, (id, host)) in records.iter_mut().take(2).zip([
        ("visible-range", "visible-range.example"),
        ("hidden-range", "hidden-range.example"),
    ]) {
        record.id = id.into();
        record.request.host = Some(host.into());
        record.request.uri = format!("http://{host}/synthetic");
        record.request.path = "/synthetic".into();
    }
    {
        let mut store = backend.state.traffic_store.blocking_lock();
        for record in records.into_iter().take(2) {
            store.add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        }
    }
    cx.dispatch_action(window, Intent::Dispatch(Refresh));
    cx.run_until_parked();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("traffic-query", cx);
        w.input("visible-range", cx);
        w.render_frame(cx);
    })
    .unwrap();
    for _ in 0..100 {
        runtime.block_on(async {
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        });
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
        })
        .unwrap();
    }
    let errors = Rc::new(std::cell::Cell::new(0));
    let count = errors.clone();
    let exports = Rc::new(std::cell::Cell::new(0));
    let exported = exports.clone();
    let _watch = cx.update(|cx| {
        cx.subscribe(&view, move |_, event: &WorkspaceEvent, _| {
            if matches!(event, WorkspaceEvent::HarExported(_)) {
                exported.set(exported.get() + 1);
            }
            if matches!(event, WorkspaceEvent::Notice(_)) {
                count.set(count.get() + 1);
            }
        })
    });
    cx.simulate_keystrokes(window, "secondary-s");
    assert!(!cx.did_prompt_for_new_path());
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("har-export-cancel").is_some());
        assert!(w.try_find("har-export-matching").is_some());
        w.click("har-export-matching", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| None);
    cx.dispatch_action(window, Intent::Dispatch(ImportHar));
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    let pump = |cx: &TestAppContext| {
        runtime.block_on(async {
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        });
        cx.run_until_parked();
    };
    pump(cx);
    assert!(cx.read(|cx| cx.global::<System>().export.is_none()));
    let file = dir.path().join("测试 文件.har");
    cx.simulate_keystrokes(window, "secondary-s");
    assert!(!cx.did_prompt_for_new_path());
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("har-export-matching", cx);
    })
    .unwrap();
    assert_eq!((errors.get(), exports.get()), (0, 0));
    // Readonly file in a disposable directory. A privileged runner can still
    // write it, so use the directory itself as a deterministic failure there.
    let protected = dir.path().join("readonly.har");
    fs::write(&protected, "original").unwrap();
    let mut permissions = fs::metadata(&protected).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&protected, permissions).unwrap();
    let denied = fs::OpenOptions::new().write(true).open(&protected).is_err();
    cx.simulate_new_path_selection(|_| {
        Some(if denied {
            protected.clone()
        } else {
            dir.path().to_owned()
        })
    });
    for _ in 0..100 {
        pump(cx);
        if errors.get() != 0 {
            break;
        }
    }
    assert_eq!((errors.get(), exports.get()), (1, 0));
    assert_eq!(fs::read(&protected).unwrap(), b"original");
    assert!(cx.read(|cx| cx.global::<System>().export.is_none()));
    cx.simulate_keystrokes(window, "secondary-s");
    assert!(!cx.did_prompt_for_new_path());
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("har-export-matching", cx);
    })
    .unwrap();
    cx.simulate_new_path_selection(|_| Some(file.clone()));
    for _ in 0..100 {
        pump(cx);
        if cx.read(|cx| cx.global::<System>().export.is_some()) {
            break;
        }
    }
    assert_eq!(
        cx.read(|cx| cx.global::<System>().export.clone()),
        Some(file.clone())
    );
    assert_eq!((errors.get(), exports.get()), (1, 1));
    let json: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert!(json["log"]["entries"].is_array());
    let child = cx.open_window(size(px(330.), px(250.)), |_, _| gpui_kit::Empty);
    cx.update_window(child.into(), |_, w, _| w.remove_window())
        .unwrap();
    assert!(cx.read(|cx| cx.has_global::<System>()));
    assert!(!path.exists());
    cx.update_window(window, |_, w, _| w.remove_window())
        .unwrap();
    assert!(!cx.read(|cx| cx.has_global::<System>()));
    assert!(path.exists());
    fs::write(&path, "external").unwrap();
    cx.update(|cx| {
        finish(None, cx);
        finish(None, cx);
    });
    assert_eq!(fs::read(&path).unwrap(), b"external");
}

#[gpui_kit::test]
async fn input_composition_keeps_focus_and_does_not_dispatch(cx: &mut TestAppContext) {
    use gpui_kit::{
        App, Context, ElementInputHandler, IntoElement, Render, Window,
        component::input::{Input, InputState},
        test::TestInput,
    };
    struct Field(Entity<InputState>);
    impl Render for Field {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Input::new(&self.0).id("ime")
        }
    }
    let opening = cx.update(|cx| {
        gpui_kit::init(cx);
        menu::bind(cx);
        cx.on_action(|_: &Intent, _: &mut App| panic!("command during composition"));
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            let input = cx.new(|cx| InputState::new(w, cx));
            cx.new(|_| Field(input))
        })
    });
    let (window, field) = opening.await.unwrap();
    cx.update_window(window, |_, w, cx| {
        w.render_frame(cx);
        w.click("ime", cx);
        let handler = ElementInputHandler::new(w.find("ime").bounds(), field.read(cx).0.clone());
        let mut ime = TestInput::new(handler, w);
        ime.compose_text(None, "ceshi", Some(5..5), cx);
        assert_eq!(ime.marked_text_range(cx), Some(0..5));
        ime.commit_text("测试", cx);
        assert_eq!(ime.marked_text_range(cx), None);
        assert_eq!(w.find("ime").focused(), Some(true));
        assert_eq!(w.find("ime").value(), Some("测试"));
    })
    .unwrap();
}
