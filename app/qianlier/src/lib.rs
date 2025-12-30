mod app_menus;
mod config;
mod container;
mod home;
mod indicator_story;
pub mod log;
mod model;
mod service;
mod themes;
mod title_bar;
pub mod ui;

use actions::*;
use gpui::{
    Action, AnyElement, App, AppContext, Bounds, Div, Entity, Global, IntoElement, KeyBinding,
    ParentElement, Pixels, RenderOnce, SharedString, Size, StyleRefinement, Styled,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    point, px, rems, size,
};

use release_channel::ReleaseChannel;
use serde::{Deserialize, Serialize};

use gpui_component::{
    ActiveTheme, Root, TitleBar, dock::register_panel, group_box::GroupBox, h_flex,
    scroll::ScrollbarShow,
};
use tracing::{debug, info};
use tracing_subscriber::{layer::SubscriberExt as _, util::SubscriberInitExt as _};
use util::ResultExt;

use crate::{
    container::Container, log::init_logger, service::Service, ui::settings::SettingsWindow,
};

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
                let root = cx.new(|cx| Container::new(title.clone(), window, cx));

                cx.new(|cx| Root::new(root, window, cx))
            })
            .expect("failed to open window");

        window
            .update(cx, |_, window, _| {
                window.activate_window();
                window.set_window_title(&title);
            })
            .expect("failed to update window");

        Ok::<_, anyhow::Error>(())
    })
    .detach();
}

pub fn init(cx: &mut App) {
    init_logger(Some(""));

    gpui_component::init(cx);
    AppState::init(cx);
    Service::init(cx);
    themes::init(cx);
    app_menus::init(APP_NAME, cx);

    let http_client = std::sync::Arc::new(
        reqwest_client::ReqwestClient::user_agent("gpui-component/story").unwrap(),
    );
    cx.set_http_client(http_client);

    cx.bind_keys([
        KeyBinding::new("/", ToggleSearch, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-o", Open, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("ctrl-o", Open, None),
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-q", Quit, None),
        #[cfg(not(target_os = "macos"))]
        KeyBinding::new("alt-f4", Quit, None),
    ]);

    cx.on_action(|_: &Quit, cx: &mut App| {
        cx.quit();
    });

    cx.on_action(|_: &OpenSettings, cx: &mut App| {
        // let window_handle = window
        //                 .window_handle()
        //                 .downcast::<Workspace>()
        //                 .expect("Workspaces are root Windows");
        open_settings_editor(cx);
    });

    register_panel(cx, APP_NAME, |_, _, info, window, cx| {
        // let state = match info {
        //     // PanelInfo::Panel(value) => StoryState::from_value(value.clone()),
        //     _ => {
        //         unreachable!("Invalid PanelInfo: {:?}", info)
        //     }
        // };

        let view = cx.new(|cx| {
            let container = Container::new(APP_NAME, window, cx);

            cx.on_focus_in(
                &container.focus_handle,
                window,
                |this: &mut Container, _, _| {
                    println!("StoryContainer focus in: {}", this.name);
                },
            )
            .detach();

            // container.closable = true;
            // container.zoomable = None;
            container
        });
        Box::new(view)
    });

    cx.activate(true);
}

fn open_settings_editor(cx: &mut App) {
    let existing_window = cx
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<SettingsWindow>());

    if let Some(existing_window) = existing_window {
        existing_window
            .update(cx, |settings_window, window, cx| {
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

        cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Zed — Settings".into()),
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
            },
            |window, cx| {
                let settings_window = cx.new(|cx| SettingsWindow::new(window, cx));
                settings_window.update(cx, |settings_window, cx| {
                    // if let Some(path) = path {
                    //     open_path(&path, open_project_settings, settings_window, window, cx);
                    // } else if open_project_settings {
                    //     if let Some(file_index) = settings_window
                    //         .files
                    //         .iter()
                    //         .position(|(file, _)| file.worktree_id().is_some())
                    //     {
                    //         settings_window.change_file(file_index, window, cx);
                    //     }

                    //     settings_window.fetch_files(window, cx);
                    // }
                });

                settings_window
            },
        )
        .log_err();
    });
}

#[derive(IntoElement)]
struct StorySection {
    base: Div,
    title: SharedString,
    sub_title: Vec<AnyElement>,
    children: Vec<AnyElement>,
}

impl StorySection {
    pub fn sub_title(mut self, sub_title: impl IntoElement) -> Self {
        self.sub_title.push(sub_title.into_any_element());
        self
    }

    #[allow(unused)]
    fn max_w_md(mut self) -> Self {
        self.base = self.base.max_w(rems(48.));
        self
    }

    #[allow(unused)]
    fn max_w_lg(mut self) -> Self {
        self.base = self.base.max_w(rems(64.));
        self
    }

    #[allow(unused)]
    fn max_w_xl(mut self) -> Self {
        self.base = self.base.max_w(rems(80.));
        self
    }

    #[allow(unused)]
    fn max_w_2xl(mut self) -> Self {
        self.base = self.base.max_w(rems(96.));
        self
    }
}

impl ParentElement for StorySection {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for StorySection {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.base.style()
    }
}

impl RenderOnce for StorySection {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        GroupBox::new()
            .outline()
            .title(
                h_flex()
                    .justify_between()
                    .w_full()
                    .gap_4()
                    .child(self.title)
                    .children(self.sub_title),
            )
            .content_style(
                StyleRefinement::default()
                    .rounded(cx.theme().radius_lg)
                    .overflow_x_hidden()
                    .items_center()
                    .justify_center(),
            )
            .child(self.base.children(self.children))
    }
}

pub(crate) fn section(title: impl Into<SharedString>) -> StorySection {
    StorySection {
        title: title.into(),
        sub_title: vec![],
        base: h_flex()
            .flex_wrap()
            .justify_center()
            .items_center()
            .w_full()
            .gap_4(),
        children: vec![],
    }
}

#[derive(Debug)]
pub enum ContainerEvent {
    Close,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StoryState {
    pub story_klass: SharedString,
}

impl StoryState {
    fn to_value(&self) -> serde_json::Value {
        serde_json::json!({
            "story_klass": self.story_klass,
        })
    }

    fn from_value(value: serde_json::Value) -> Self {
        serde_json::from_value(value).unwrap()
    }
}
