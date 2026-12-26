mod system;
use gpui_kit::*;
use qianlier::Backend;
use std::sync::Arc;
actions!(qianlier, [CloseInspector, QuitInspector]);
fn default_window_size() -> Size<Pixels> {
    size(px(1220.), px(790.))
}

fn minimum_window_size() -> Size<Pixels> {
    size(px(880.), px(540.))
}

// AppKit can terminate without returning to main. Finish recovery before
// returning the quit observer's future to GPUI's bounded async shutdown.
fn shutdown_once(
    once: &std::sync::Once,
    executor: &tokio::runtime::Handle,
    shutdown: impl Future<Output = Result<(), String>>,
) {
    once.call_once(|| {
        if let Err(error) = executor.block_on(shutdown) {
            eprintln!("Exit recovery failed: {error}");
        }
    });
}

fn main() -> std::io::Result<()> {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--version")) {
        println!(concat!("Qianlier ", env!("CARGO_PKG_VERSION")));
        return Ok(());
    }

    // Experimental advisory lock, disabled unless the host explicitly opts in.
    let _instance = if std::env::var_os("QIANLIER_EXPERIMENTAL_SINGLE_INSTANCE").as_deref()
        == Some(std::ffi::OsStr::new("1"))
    {
        let Some(instance) = system::acquire()? else {
            return Ok(());
        };
        Some(instance)
    } else {
        None
    };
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
    let app = gpui_kit::application().with_assets(gpui_kit::assets::AllAssets);
    app.run(move |cx| {
        gpui_kit::init(cx);
        // Standalone bindings belong to this host. Embedders own window lifecycle.
        cx.bind_keys(inspector_bindings());
        cx.on_action(|_: &QuitInspector, cx| cx.quit());
        cx.on_action(|_: &CloseInspector, cx| {
            cx.defer(|cx| {
                // The application can lose key-window status between dispatch and
                // the deferred callback. Never guess among multiple windows.
                let target = cx
                    .active_window()
                    .or_else(|| match cx.windows().as_slice() {
                        [only] => Some(*only),
                        _ => None,
                    });
                if let Some(window) = target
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
            shutdown_once(&on_quit, &executor, owner.shutdown());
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
                default_window_size(),
                cx,
            ))),
            window_min_size: Some(minimum_window_size()),
            ..gpui_kit::component::TitleBar::window_options()
        };
        let options = system::window_options(options, cx);
        let workspace_backend = backend.clone();
        let workspace_handle = handle.clone();
        let opening = gpui_kit::open_window(options, cx, move |window, cx| {
            window.set_window_title("Qianlier — Traffic Inspector");
            cx.activate(true);
            let view =
                qianlier_desktop::mount(workspace_backend, workspace_handle, settings, window, cx);
            view.update(cx, |s, cx| s.restore_appearance(window, cx));
            view
        });
        cx.spawn(async move |cx| match opening.await {
            Ok((window, view)) => {
                cx.update(|cx| system::install(window, view, backend, handle, cx))
            }
            Err(error) => {
                eprintln!("Window failed: {error}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    shutdown_once(&shutdown, runtime.handle(), core.shutdown());
    Ok(())
}

fn inspector_bindings() -> [KeyBinding; 2] {
    let (close, quit) = if cfg!(target_os = "macos") {
        ("cmd-w", "cmd-q")
    } else {
        ("ctrl-w", "ctrl-q")
    };
    [
        KeyBinding::new(close, CloseInspector, None),
        KeyBinding::new(quit, QuitInspector, None),
    ]
}

#[cfg(test)]
mod tests {
    use super::{CloseInspector, QuitInspector, inspector_bindings};
    #[test]
    fn slow_recovery_finishes_before_quit_and_fallback_only_once() {
        use std::{
            sync::Once,
            time::{Duration, Instant},
        };
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let once = Once::new();
        let elapsed = Instant::now();
        let delay = Duration::from_millis(250);
        let mut steps = Vec::new();
        for _ in 0..2 {
            super::shutdown_once(&once, runtime.handle(), async {
                steps.push("restore");
                tokio::time::sleep(delay).await;
                steps.push("disconnect");
                Ok(())
            });
            assert_eq!(steps, ["restore", "disconnect"]);
        }
        assert!(elapsed.elapsed() >= delay);
        println!(
            "Injected recovery 250 ms, synchronous quit and fallback took {} ms",
            elapsed.elapsed().as_millis()
        );
    }

    #[test]
    fn standalone_shortcuts_bind_close_and_quit_once() {
        let [close, quit] = inspector_bindings();
        assert_eq!(close.keystrokes().len(), 1);
        assert_eq!(quit.keystrokes().len(), 1);
        assert!(close.action().as_any().is::<CloseInspector>());
        assert!(quit.action().as_any().is::<QuitInspector>());
        for (binding, key) in [(close, "w"), (quit, "q")] {
            let stroke = binding.keystrokes()[0].inner();
            assert_eq!(stroke.key, key);
            assert_eq!(stroke.modifiers.platform, cfg!(target_os = "macos"));
            assert_eq!(stroke.modifiers.control, !cfg!(target_os = "macos"));
        }
    }
}
