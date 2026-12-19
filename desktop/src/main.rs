use gpui_kit::*;
use qianlier::Backend;
use std::sync::Arc;
actions!(qianlier, [CloseInspector, QuitInspector]);
fn main() -> std::io::Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    let _guard = runtime.enter();
    if let Err(e) = qianlier::logging::init() {
        eprintln!("{e}")
    }
    let core = Arc::new(Backend::open());
    let backend = core.clone();
    let shutdown = Arc::new(std::sync::Once::new());
    let on_quit = shutdown.clone();
    let settings = runtime.block_on(async { core.state.settings.lock().await.clone() });
    let handle = runtime.handle().clone();
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        // Standalone bindings belong to this host. Embedders own window lifecycle.
        cx.bind_keys([
            KeyBinding::new("secondary-w", CloseInspector, None),
            KeyBinding::new("secondary-q", QuitInspector, None),
        ]);
        cx.on_action(|_: &QuitInspector, cx| cx.quit());
        cx.on_action(|_: &CloseInspector, cx| {
            cx.defer(|cx| {
                if let Some(window) = cx.active_window()
                    && let Err(e) = window.update(cx, |_, w, _| w.remove_window())
                {
                    eprintln!("Close window failed: {e}");
                }
            });
        });
        let owner = backend.clone();
        let executor = handle.clone();
        // AppKit terminate does not return. Restore before GPUI's bounded async shutdown.
        cx.on_app_quit(move |_| {
            on_quit.call_once(|| {
                if let Err(e) = executor.block_on(owner.shutdown()) {
                    eprintln!("Exit recovery failed: {e}")
                }
            });
            std::future::ready(())
        })
        .detach();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1220.), px(790.)),
                cx,
            ))),
            window_min_size: Some(size(px(880.), px(540.))),
            ..Default::default()
        };
        if let Err(error) = gpui_kit::open_window(options, cx, |window, cx| {
            window.set_window_title("Qianlier — Traffic Inspector");
            cx.activate(true);
            qianlier_desktop::mount(backend, handle, settings, window, cx)
        }) {
            eprintln!("Window failed: {error}");
            cx.quit();
        }
    });
    shutdown.call_once(|| {
        if let Err(e) = runtime.block_on(core.shutdown()) {
            eprintln!("Exit recovery failed: {e}")
        }
    });
    Ok(())
}
