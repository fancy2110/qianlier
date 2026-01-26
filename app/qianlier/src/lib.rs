mod app_menus;
mod boot_tasks;
mod config;
mod home;
pub mod log;
mod model;
mod service;
mod themes;
mod title_bar;
pub mod ui;

use gpui::{
    Action, App, AppContext, Bounds, Entity, Global, Pixels, SharedString, Size, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, point, px, size,
};

use serde::Deserialize;

use gpui_component::{Root, TitleBar, scroll::ScrollbarShow};
use task_graph::TaskExecutor;
use tracing::error;

use crate::{home::Home, ui::settings_window::SettingsWindow};

rust_i18n::i18n!("locales", fallback = "en");

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = story, no_json)]
pub struct SelectScrollbarShow(ScrollbarShow);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = story, no_json)]
pub struct SelectLocale(SharedString);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = story, no_json)]
pub struct SelectFont(usize);

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = story, no_json)]
pub struct SelectRadius(usize);

pub const APP_NAME: &str = "Qianlier";

pub(crate) const DEFAULT_WINDOW_SIZE: Size<Pixels> = size(px(1536.), px(864.));

/// A 6:5 aspect ratio minimum window size to be used for functional,
/// additional-to-main-Zed windows, like the settings and rules library windows.
pub const DEFAULT_ADDITIONAL_WINDOW_SIZE: Size<Pixels> = size(px(900.0), px(750.0));

pub struct AppState {
    pub invisible_panels: Entity<Vec<SharedString>>,
    pub proxy_mode_enabled: bool,
}

impl AppState {
    fn init(cx: &mut App) {
        let state = Self {
            invisible_panels: cx.new(|_| Vec::new()),
            proxy_mode_enabled: true,
        };
        cx.set_global::<AppState>(state);
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn global_mut(cx: &mut App) -> &mut Self {
        cx.global_mut::<Self>()
    }
}

impl Global for AppState {}

///创建window 用于显示主要的GUI
pub fn create_new_window_with_size(title: &str, window_size: Option<Size<Pixels>>, cx: &mut App) {
    let mut window_size = window_size.unwrap_or(size(px(1600.0), px(1200.0)));
    if let Some(display) = cx.primary_display() {
        let display_size = display.bounds().size;
        window_size.width = window_size.width.min(display_size.width * 0.85);
        window_size.height = window_size.height.min(display_size.height * 0.85);
    }
    let window_bounds = Bounds::centered(None, window_size, cx);
    let title = SharedString::from(title.to_string());

    cx.spawn(async move |cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(window_bounds)),
            titlebar: Some(TitleBar::title_bar_options()),
            window_min_size: Some(gpui::Size {
                width: px(480.),
                height: px(320.),
            }),
            kind: WindowKind::Normal,
            #[cfg(target_os = "linux")]
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            #[cfg(target_os = "linux")]
            window_decorations: Some(gpui::WindowDecorations::Client),
            ..Default::default()
        };

        let window = cx
            .open_window(options, |window, cx| {
                let root = cx.new(|cx| Home::new(title.clone(), window, cx));

                cx.new(|cx| Root::new(root, window, cx))
            })
            .expect("failed to open window");

        window
            .update(cx, |_, window, _| {
                window.activate_window();
                window.set_window_title("hello");
            })
            .expect("failed to update window");

        Ok::<_, anyhow::Error>(())
    })
    .detach();
}

pub(crate) fn open_settings_editor(cx: &mut App) {
    let existing_window = cx
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<SettingsWindow>());

    if let Some(existing_window) = existing_window {
        existing_window
            .update(cx, |_, window, _| {
                // settings_window.original_window = Some(workspace_handle);
                window.activate_window();
                // if let Some(path) = path {
                //     open_path(path, open_project_settings, settings_window, window, cx);
                // } else if open_project_settings {
                //     if let Some(file_index) = settings_window
                //         .files
                //         .iter()
                //         .position(|(file, _)| file.worktree_id().is_some())
                //     {
                //         settings_window.change_file(file_index, window, cx);
                //     }

                //     cx.notify();
                // }
            })
            .ok();
        return;
    }

    cx.defer(move |cx| {
        // let current_rem_size: f32 = theme::ThemeSettings::get_global(cx).ui_font_size(cx).into();
        let current_rem_size: f32 = 16.0;

        let default_bounds = DEFAULT_ADDITIONAL_WINDOW_SIZE;
        let default_rem_size = 16.0;
        let scale_factor = current_rem_size / default_rem_size;
        let scaled_bounds: gpui::Size<Pixels> = default_bounds.map(|axis| axis * scale_factor);

        let app_id = APP_NAME;
        let window_decorations = match std::env::var("ZED_WINDOW_DECORATIONS") {
            Ok(val) if val == "server" => gpui::WindowDecorations::Server,
            Ok(val) if val == "client" => gpui::WindowDecorations::Client,
            _ => gpui::WindowDecorations::Client,
        };

        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Qianlier — Settings".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(12.0), px(12.0))),
            }),
            focus: true,
            show: true,
            is_movable: true,
            kind: gpui::WindowKind::Floating,
            window_background: WindowBackgroundAppearance::Blurred,
            app_id: Some(app_id.to_owned()),
            window_decorations: Some(window_decorations),
            window_min_size: Some(gpui::Size {
                width: px(360.0),
                height: px(240.0),
            }),
            window_bounds: Some(WindowBounds::centered(scaled_bounds, cx)),
            ..Default::default()
        };
        let settings_window = cx.open_window(options, |window, cx| {
            let root = cx.new(|cx| SettingsWindow::new(window, cx));
            cx.new(|cx| Root::new(root, window, cx))
        });

        match settings_window {
            Ok(window) => {
                let _ = window.update(cx, |_, window, _| {
                    window.activate_window();
                });
            }
            Err(err) => {
                error!("open settings window failed, {}", err);
            }
        }
    });
}

pub fn init(cx: &mut App) {
    let mut executor = TaskExecutor::new();

    let task = executor.run_all(cx);
    task.detach();

    cx.activate(true);
}

#[derive(Debug)]
pub enum ContainerEvent {
    Close,
}
