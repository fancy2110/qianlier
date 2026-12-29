use gpui_kit::test::TestWindowExt;

#[test]
fn ui_backend_constructs_and_releases_without_service_start() {
    let runtime = tokio::runtime::Runtime::new().expect("create test runtime");
    let backend =
        std::sync::Arc::new(runtime.block_on(async { qianlier::Backend::for_ui_tests() }));
    let released = std::sync::Arc::downgrade(&backend);
    drop(backend);
    assert!(released.upgrade().is_none());
    drop(runtime);
}

#[test]
fn ui_backend_rejects_system_proxy_and_empty_restore_is_inert() {
    let runtime = tokio::runtime::Runtime::new().expect("create test runtime");
    let backend = runtime.block_on(async { qianlier::Backend::for_ui_tests() });
    let mut manager = backend
        .state
        .system_proxy
        .lock()
        .expect("lock UI test proxy manager");
    assert!(manager.enable("Wi-Fi", "127.0.0.1", 8080).is_err());
    manager
        .restore()
        .expect("empty UI fixture restore is inert");
    drop(manager);
    drop(backend);
    drop(runtime);
}

#[gpui_kit::test]
fn ui_proxy_workspace_blurs_and_reactivates_without_service_start(
    cx: &mut gpui_kit::TestAppContext,
) {
    cx.update(gpui_kit::init);
    let runtime = tokio::runtime::Runtime::new().expect("create test runtime");
    let backend =
        std::sync::Arc::new(runtime.block_on(async { qianlier::Backend::for_ui_tests() }));
    let mut workspace = None;
    let (_root, visual) = cx.add_window_view(|window, cx| {
        let view = super::mount(
            backend.clone(),
            runtime.handle().clone(),
            qianlier::settings::DaoSettings::default(),
            window,
            cx,
        );
        workspace = Some(view.clone());
        gpui_kit::component::Root::new(view, window, cx)
    });
    let workspace = workspace.expect("workspace mounted");
    visual.update(|window, cx| window.render_frame(cx));
    visual.cx.update(|cx| {
        let view = workspace.read(cx);
        assert_eq!(view.route, super::Route::Proxy);
        assert_eq!(view.status, "Idle");
    });
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    visual.update(|window, _| assert!(window.is_window_active()));
    let (observer_base, reactivation_base, refresh_base) = visual.cx.update(|cx| {
        let view = workspace.read(cx);
        (
            view.window_activation_observer_hits,
            view.window_reactivation_branch_hits,
            view.system_refresh_entry_hits,
        )
    });

    visual.deactivate_window();
    visual.update(|window, _| assert!(!window.is_window_active()));
    visual.run_until_parked();
    let after_deactivate = visual.cx.update(|cx| {
        let view = workspace.read(cx);
        (
            view.window_activation_observer_hits,
            view.window_reactivation_branch_hits,
            view.system_refresh_entry_hits,
        )
    });
    assert_eq!(after_deactivate.0 - observer_base, 1);
    assert_eq!(after_deactivate.1 - reactivation_base, 0);
    assert_eq!(after_deactivate.2 - refresh_base, 0);

    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    visual.update(|window, _| assert!(window.is_window_active()));
    let after_activate = visual.cx.update(|cx| {
        let view = workspace.read(cx);
        (
            view.window_activation_observer_hits,
            view.window_reactivation_branch_hits,
            view.system_refresh_entry_hits,
        )
    });
    assert_eq!(after_activate.0 - observer_base, 2);
    assert_eq!(after_activate.1 - reactivation_base, 1);
    assert_eq!(after_activate.2 - refresh_base, 1);
    println!(
        "observer_delta={} deactivation_reactivation_branch_delta={} deactivation_refresh_delta={} total_reactivation_branch_delta={} total_refresh_delta={}",
        after_deactivate.0 - observer_base,
        after_deactivate.1 - reactivation_base,
        after_deactivate.2 - refresh_base,
        after_activate.1 - reactivation_base,
        after_activate.2 - refresh_base,
    );
    drop(workspace);
    drop(backend);
    drop(runtime);
    visual.run_until_parked();
}
