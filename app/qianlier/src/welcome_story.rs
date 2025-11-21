use gpui::{
    App, AppContext, Context, Element, Entity, FocusHandle, Focusable, IntoElement, ParentElement,
    Render, Styled as _, Window, div, px, relative,
};

use gpui_component::{
    ActiveTheme,
    dock::PanelControl,
    h_flex,
    resizable::{ResizableState, h_resizable, resizable_panel},
    sidebar::{Sidebar, SidebarHeader},
    text::TextView,
    v_flex,
};

use crate::{
    Story,
    ui::{content::ContentPanel, session_list_panel::SessionPanel, status_bar::StatusBar},
};

pub struct WelcomeStory {
    focus_handle: FocusHandle,
    filter_state: Entity<ResizableState>,
    session_panel: Entity<SessionPanel>,
    content_panel: Entity<ContentPanel>,
    status_bar: Entity<StatusBar>,
}

impl WelcomeStory {
    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        let session_panel = SessionPanel::view(window, cx);
        let status_bar = StatusBar::view(window, cx);
        let content_panel = ContentPanel::view(window, cx);
        cx.new(|cx| Self {
            focus_handle: cx.focus_handle(),
            filter_state: ResizableState::new(cx),
            session_panel,
            status_bar,
            content_panel,
        })
    }
}

impl Story for WelcomeStory {
    fn title() -> &'static str {
        "Introduction"
    }

    fn description() -> &'static str {
        "UI components for building fantastic desktop application by using GPUI."
    }

    fn new_view(window: &mut Window, cx: &mut App) -> Entity<impl Render> {
        Self::view(window, cx)
    }

    fn zoomable() -> Option<PanelControl> {
        None
    }

    fn paddings() -> gpui::Pixels {
        px(0.)
    }
}

impl Focusable for WelcomeStory {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for WelcomeStory {
    fn render(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        v_flex()
            .flex_1()
            .h_full()
            .overflow_x_hidden()
            .child(
                h_resizable("proxy-container", self.filter_state.clone())
                    .child(
                        resizable_panel()
                            .size(px(255.))
                            .size_range(px(200.)..px(320.))
                            .child(self.session_panel.clone().into_any_element()),
                    )
                    .child(self.content_panel.clone().into_any_element()),
            )
            .child(self.status_bar.clone())
    }
}
