use gpui_kit::{AppContext, TestAppContext, component::Root, px, size, test::TestWindowExt};
use qianlier::{Backend, settings::DaoSettings};
use std::sync::Arc;

#[gpui_kit::test]
fn mounted_workspace_switches_locale_and_edits_chinese(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let backend = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
    cx.update(gpui_kit::init);
    for width in [880., 1220.] {
        let mut workspace = None;
        let handle = cx.open_window(size(px(width), px(650.)), |w, cx| {
            let view = super::mount(
                backend.clone(),
                runtime.handle().clone(),
                DaoSettings::default(),
                w,
                cx,
            );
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
            w.click("tree", cx);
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
