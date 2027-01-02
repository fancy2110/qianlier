//! Standalone host adapters. Only main owns service shutdown and window lifetime.
mod menu;
mod notification;
mod placement;
#[cfg(target_os = "macos")]
mod tray;

use gpui_kit::{AnyWindowHandle, App, Entity, Global, Subscription, Task, WeakEntity, WindowId};
use menu::Intent;
pub(crate) use placement::window_options;
use qianlier_desktop::{Workspace, WorkspaceEvent};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Optional host gate. Keep the file open for the lifetime of the backend.
/// Never unlink a live lock inode, even on normal exit.
pub(crate) struct Instance {
    _lock: fs::File,
}

pub(crate) fn acquire() -> io::Result<Option<Instance>> {
    lock_in(&qianlier::settings::config_dir())
}

fn lock_in(dir: &Path) -> io::Result<Option<Instance>> {
    fs::create_dir_all(dir)?;
    let path = dir.join("desktop.lock");
    if path.is_symlink() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(Instance { _lock: file })),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

struct System {
    window: AnyWindowHandle,
    view: WeakEntity<Workspace>,
    export: Option<PathBuf>,
    menu: Option<menu::State>,
    notification: Option<Task<()>>,
    _events: Subscription,
    _workspace: Subscription,
    #[cfg(target_os = "macos")]
    tray: Option<tray::Tray>,
}
impl Global for System {}

impl System {
    fn menu_state(&self, workspace: &Workspace) -> menu::State {
        let mut state = menu::State::new(
            workspace.locale(),
            workspace.route(),
            workspace.status(),
            workspace.can_toggle_proxy(),
            self.export.is_some(),
        );
        state.replay = workspace.replaying();
        state.toggle_tree = workspace.can_toggle_tree();
        state
    }
}

fn sync(cx: &mut App) {
    let Some(system) = cx.try_global::<System>() else {
        return;
    };
    let Some(view) = system.view.upgrade() else {
        return;
    };
    let state = system.menu_state(view.read(cx));
    if system.menu == Some(state) {
        return;
    }
    #[cfg(target_os = "macos")]
    if let Some(tray) = &system.tray {
        tray.sync(state);
    }
    state.set_menus(cx);
    cx.global_mut::<System>().menu = Some(state);
}

fn feedback(
    view: &Entity<Workspace>,
    window: AnyWindowHandle,
    message: &'static str,
    cx: &mut App,
) {
    if window
        .update(cx, |_, w, cx| {
            view.update(cx, |s, cx| s.host_error(message, w, cx))
        })
        .is_err()
    {
        eprintln!("Main window closed before feedback");
    }
}

fn notify(cx: &mut App) {
    let system = cx.global::<System>();
    if system.notification.is_some() || cx.active_window() == Some(system.window) {
        return;
    }
    let Some(view) = system.view.upgrade() else {
        return;
    };
    let locale = view.read(cx).locale();
    let owner = system.view.clone();
    let window = system.window;
    let task = cx.spawn(async move |cx| {
        let outcome = notification::send(locale).await;
        cx.update(|cx| {
            cx.defer(move |cx| {
                if cx
                    .try_global::<System>()
                    .is_some_and(|s| s.window == window)
                {
                    cx.global_mut::<System>().notification = None;
                    if let Some(text) = outcome.feedback(locale)
                        && let Some(view) = owner.upgrade()
                    {
                        feedback(&view, window, text, cx);
                    }
                }
            })
        });
    });
    cx.global_mut::<System>().notification = Some(task);
}

// Only a completed user-selected export or the backend-owned log directory.
// Never pass traffic text or a URL to the system opener.
fn valid_target(path: &Path, directory: bool) -> bool {
    path.is_absolute()
        && path.to_str().is_some()
        && !path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        && fs::symlink_metadata(path)
            .is_ok_and(|m| if directory { m.is_dir() } else { m.is_file() })
}

enum Source {
    App,
    #[cfg(target_os = "macos")]
    Tray,
}

fn perform(intent: Intent, source: Source, cx: &mut App) {
    let Some(system) = cx.try_global::<System>() else {
        return;
    };
    let Some(view) = system.view.upgrade() else {
        return;
    };
    let window = system.window;
    let s = view.read(cx);
    let locale = s.locale();
    // AppKit may resolve an equivalent before the GPUI input sees it.
    if s.inspector_modal() {
        if matches!(source, Source::App)
            && let Intent::Dispatch(command) = intent
            && let Err(error) = window.update(cx, |_, w, cx| {
                view.update(cx, |s, cx| s.modal_command(command, w, cx))
            })
        {
            eprintln!("Dialog command unavailable: {error}");
        }
        return;
    }
    if !system.menu_state(s).enabled(intent) {
        return;
    }
    match intent {
        Intent::Dispatch(command) => {
            if window
                .update(cx, |_, w, cx| {
                    // AppKit can match an equivalent before the input client
                    // gets the key. Leave marked text with its focused owner.
                    if matches!(source, Source::App)
                        && matches!(
                            command,
                            qianlier_desktop::DesktopCommand::Start
                                | qianlier_desktop::DesktopCommand::ToggleTree
                        )
                        && menu::is_composing(w, cx)
                    {
                        return;
                    }
                    view.update(cx, |s, cx| s.dispatch(command, w, cx))
                })
                .is_err()
            {
                eprintln!("Main window unavailable for command");
            }
        }
        Intent::OpenLogs => {
            if let Some(path) = qianlier::logging::log_directory().filter(|p| valid_target(p, true))
            {
                cx.open_with_system(&path);
            } else {
                feedback(
                    &view,
                    window,
                    locale.text("Logs folder unavailable.", "日志文件夹不可用。"),
                    cx,
                );
            }
        }
        Intent::RevealExport => {
            if let Some(path) = system.export.as_ref().filter(|p| valid_target(p, false)) {
                cx.reveal_path(path);
            } else {
                cx.global_mut::<System>().export = None;
                sync(cx);
                feedback(
                    &view,
                    window,
                    locale.text("Export unavailable.", "导出文件不可用。"),
                    cx,
                );
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn show(toggle: bool, cx: &mut App) {
    let Some(system) = cx.try_global::<System>() else {
        return;
    };
    let window = system.window;
    if window
        .update(cx, |_, w, cx| {
            if toggle && w.is_visible() {
                if cx.windows().len() > 1 {
                    w.minimize_window();
                } else {
                    cx.hide();
                }
            } else {
                cx.activate(true);
                w.activate_window();
            }
        })
        .is_err()
    {
        eprintln!("Tray window unavailable");
    }
}

fn finish(closed: Option<WindowId>, cx: &mut App) {
    if let Some(system) = cx.try_global::<System>()
        && closed.is_none_or(|id| id == system.window.window_id())
    {
        cx.remove_global::<System>();
        placement::flush(cx);
    }
}

pub(crate) fn install(
    window: AnyWindowHandle,
    view: Entity<Workspace>,
    _backend: Arc<qianlier::Backend>,
    _runtime: tokio::runtime::Handle,
    cx: &mut App,
) {
    if cx.has_global::<System>() {
        return;
    }
    let events = cx.subscribe(&view, |_, event: &WorkspaceEvent, cx| match event {
        WorkspaceEvent::Breakpoint { .. } => notify(cx),
        WorkspaceEvent::HarExported(path) => {
            cx.global_mut::<System>().export = valid_target(path, false).then(|| path.clone());
            sync(cx);
        }
        _ => {}
    });
    // Device selection and pending operations can change without a service event.
    let workspace = cx.observe(&view, |_, cx| sync(cx));
    if window
        .update(cx, |_, w, cx| {
            placement::remember(w, cx);
            view.update(cx, |_, cx| {
                cx.observe_window_bounds(w, |_, w, cx| placement::remember(w, cx))
                    .detach()
            });
        })
        .is_err()
    {
        eprintln!("Cannot attach adapters to a closed window");
        return;
    }
    #[cfg(target_os = "macos")]
    let tray = if cfg!(test) {
        None
    } else {
        tray::Tray::new(cx)
            .map_err(|_| {
                feedback(
                    &view,
                    window,
                    view.read(cx)
                        .locale()
                        .text("Tray unavailable.", "托盘不可用。"),
                    cx,
                );
            })
            .ok()
    };
    cx.set_global(System {
        window,
        view: view.downgrade(),
        export: None,
        menu: None,
        notification: None,
        _events: events,
        _workspace: workspace,
        #[cfg(target_os = "macos")]
        tray,
    });
    menu::bind(cx);
    cx.on_action(|intent: &Intent, cx| {
        let action = *intent;
        cx.defer(move |cx| perform(action, Source::App, cx));
    });
    cx.on_window_closed(|cx, id| finish(Some(id), cx)).detach();
    cx.on_app_quit(|cx| {
        finish(None, cx);
        std::future::ready(())
    })
    .detach();
    sync(cx);
}

#[cfg(test)]
mod tests;
