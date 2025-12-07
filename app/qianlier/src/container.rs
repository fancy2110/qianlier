use gpui::{
    AnyElement, AnyView, App, AppContext as _, Context, Entity, EventEmitter, Focusable, Hsla,
    IntoElement, ParentElement as _, Pixels, Render, SharedString, Styled as _, Window, div, px,
};
use gpui_component::{
    ActiveTheme, IconName, Root, WindowExt as _,
    button::Button,
    dock::{Panel, PanelControl, PanelEvent, PanelInfo, PanelState, TitleStyle},
    notification::Notification,
    v_flex,
};

use crate::{
    AppState, ContainerEvent, ShowPanelInfo, StoryState, home::Home, title_bar::AppTitleBar,
};

pub struct Container {
    pub focus_handle: gpui::FocusHandle,
    title_bar: Entity<AppTitleBar>,
    content: Entity<Home>,
    pub name: SharedString,
    pub title_bg: Option<Hsla>,
    pub description: SharedString,
    width: Option<gpui::Pixels>,
    height: Option<gpui::Pixels>,
    closable: bool,
    zoomable: Option<PanelControl>,
    paddings: Pixels,
}

impl EventEmitter<PanelEvent> for Container {}
impl EventEmitter<ContainerEvent> for Container {}
impl Focusable for Container {
    fn focus_handle(&self, _: &App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

// App 的主容器, 包含页面内容, 对话框等
impl Container {
    pub fn new(title: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> Self {
        let title_bar = cx.new(|cx| AppTitleBar::new(title, window, cx));
        let main_content = cx.new(|cx| Home::new(window, cx));
        let focus_handle = cx.focus_handle();
        Self {
            title_bar,
            focus_handle,
            name: "".into(),
            title_bg: None,
            content: main_content,
            description: "".into(),
            width: None,
            height: None,
            closable: true,
            zoomable: Some(PanelControl::default()),
            paddings: px(16.),
        }
    }

    pub fn width(mut self, width: gpui::Pixels) -> Self {
        self.width = Some(width);
        self
    }

    pub fn height(mut self, height: gpui::Pixels) -> Self {
        self.height = Some(height);
        self
    }

    pub fn on_active(mut self, on_active: fn(AnyView, bool, &mut Window, &mut App)) -> Self {
        self
    }

    fn on_action_panel_info(
        &mut self,
        _: &ShowPanelInfo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        struct Info;
        let note = Notification::new()
            .message(format!("You have clicked panel info on: {}", self.name))
            .id::<Info>();
        window.push_notification(note, cx);
    }
}

impl Panel for Container {
    fn panel_name(&self) -> &'static str {
        "StoryContainer"
    }

    fn title(&self, _window: &Window, _cx: &App) -> AnyElement {
        self.name.clone().into_any_element()
    }

    fn title_style(&self, cx: &App) -> Option<TitleStyle> {
        if let Some(bg) = self.title_bg {
            Some(TitleStyle {
                background: bg,
                foreground: cx.theme().foreground,
            })
        } else {
            None
        }
    }

    fn closable(&self, _cx: &App) -> bool {
        self.closable
    }

    fn zoomable(&self, _cx: &App) -> Option<PanelControl> {
        self.zoomable
    }

    fn visible(&self, cx: &App) -> bool {
        !AppState::global(cx)
            .invisible_panels
            .read(cx)
            .contains(&self.name)
    }

    fn set_zoomed(&mut self, zoomed: bool, _window: &mut Window, _cx: &mut App) {
        println!("panel: {} zoomed: {}", self.name, zoomed);
    }

    fn set_active(&mut self, active: bool, _window: &mut Window, cx: &mut App) {
        println!("panel: {} active: {}", self.name, active);
    }

    // fn popup_menu(&self, menu: PopupMenu, _window: &Window, _cx: &App) -> PopupMenu {
    //     menu.menu("Info", Box::new(ShowPanelInfo))
    // }

    fn toolbar_buttons(&self, _window: &mut Window, _cx: &mut App) -> Option<Vec<Button>> {
        Some(vec![
            Button::new("info")
                .icon(IconName::Info)
                .on_click(|_, window, cx| {
                    window.push_notification("You have clicked info button", cx);
                }),
            Button::new("search")
                .icon(IconName::Search)
                .on_click(|_, window, cx| {
                    window.push_notification("You have clicked search button", cx);
                }),
        ])
    }

    fn dump(&self, _cx: &App) -> PanelState {
        let mut state = PanelState::new(self);
        let story_state = StoryState {
            story_klass: "test".into(), // story_klass: self.story_klass.clone().unwrap(),
        };
        state.info = PanelInfo::panel(story_state.to_value());
        state
    }
}

impl Render for Container {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let drawer_layer = Root::render_dialog_layer(window, cx);
        let modal_layer = Root::render_sheet_layer(window, cx);
        let notification_layer = Root::render_notification_layer(window, cx);

        div()
            .size_full()
            .child(
                v_flex()
                    .size_full()
                    .child(self.title_bar.clone())
                    .child(div().flex_1().overflow_hidden().child(self.content.clone())),
            )
            .children(drawer_layer)
            .children(modal_layer)
            .children(notification_layer)
    }
}
