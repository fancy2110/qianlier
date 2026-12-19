mod system;
use gpui_kit::*;
use qianlier::Backend;
use std::sync::Arc;
actions!(qianlier, [CloseInspector, QuitInspector]);
fn main() -> std::io::Result<()> {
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
    gpui_kit::application().run(move |cx| {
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
            window_min_size: Some(size(px(480.), px(320.))),
            ..Default::default()
        };
        let options = system::window_options(options, cx);
        match gpui_kit::open_window(options, cx, |window, cx| {
            window.set_window_title("Qianlier — Traffic Inspector");
            cx.activate(true);
            let view =
                qianlier_desktop::mount(backend.clone(), handle.clone(), settings, window, cx);
            view.update(cx, |s, cx| s.restore_appearance(window, cx));
            view
        }) {
            Ok((window, view)) => system::install(window, view, backend, handle, cx),
            Err(error) => {
                eprintln!("Window failed: {error}");
                cx.quit();
            }
        }
    });
    shutdown.call_once(|| {
        if let Err(e) = runtime.block_on(core.shutdown()) {
            eprintln!("Exit recovery failed: {e}")
        }
    });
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
