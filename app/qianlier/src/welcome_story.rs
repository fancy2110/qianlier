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

use crate::Story;

pub struct WelcomeStory {
    focus_handle: FocusHandle,
    filter_state: Entity<ResizableState>,
}

impl WelcomeStory {
    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            filter_state: ResizableState::new(cx),
        }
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
        h_resizable("gallery-container", self.filter_state.clone())
            .child(
                resizable_panel()
                    .size(px(255.))
                    .size_range(px(200.)..px(320.))
                    .child(div().child("proxy")),
            )
            .child(
                TextView::markdown("intro", include_str!("../../../README.md"), window, cx)
                    .p_4()
                    .scrollable()
                    .selectable()
                    .into_any_element(),
            )
    }
}
