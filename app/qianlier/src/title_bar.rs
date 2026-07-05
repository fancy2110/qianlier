use gpui::*;
use gpui_component::{
    button::{Button, ButtonVariants as _},
    ActiveTheme as _, Sizable as _, TitleBar,
};
use icons::IconName;

// ── Events emitted by AppTitleBar ──
#[derive(Debug, Clone)]
pub enum TitleBarEvent {
    OpenSettings,
    OpenHelp,
    ToggleTheme,
}

impl EventEmitter<TitleBarEvent> for AppTitleBar {}

pub struct AppTitleBar {
    focus_handle: FocusHandle,
}

impl AppTitleBar {
    pub fn new(
        _title: impl Into<SharedString>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
        }
    }

    fn on_settings(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TitleBarEvent::OpenSettings);
    }

    fn on_help(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TitleBarEvent::OpenHelp);
    }

    fn on_toggle_theme(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TitleBarEvent::ToggleTheme);
    }
}

impl Render for AppTitleBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = cx.theme().mode.is_dark();
        let theme_icon = if is_dark { IconName::Moon } else { IconName::Sun };

        TitleBar::new()
            .child(
                div()
                    .flex()
                    .items_center()
                    .child("Qianlier — Network Inspector"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .px_2()
                    .gap(px(4.))
                    // ── Help ──
                    .child(
                        Button::new("open-help")
                            .small()
                            .ghost()
                            .icon(IconName::HelpCircle)
                            .on_click(cx.listener(Self::on_help)),
                    )
                    // ── Theme toggle ──
                    .child(
                        Button::new("toggle-theme")
                            .small()
                            .ghost()
                            .icon(theme_icon)
                            .on_click(cx.listener(Self::on_toggle_theme)),
                    )
                    // ── Settings ──
                    .child(
                        Button::new("open-settings")
                            .small()
                            .ghost()
                            .icon(IconName::Settings2)
                            .on_click(cx.listener(Self::on_settings)),
                    ),
            )
    }
}
