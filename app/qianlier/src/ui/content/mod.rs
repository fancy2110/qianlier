use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext, Context, Element, Entity, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder,
};
use gpui_component::{ActiveTheme, h_flex, tab::TabBar, v_flex};

use crate::{
    model::Session,
    ui::content::{overview_tab::OverviewPanel, payload_tab::PayloadPanel},
};

pub mod http_request_content;
pub mod overview_tab;
pub mod payload_tab;

//Tab content view for every tab
trait TabPanel: Render + Sized {
    fn title() -> &'static str;

    fn new_view(window: &mut Window, cx: &mut App) -> Entity<impl Render>;
}

struct Tab {
    pub name: SharedString,
    panel: Option<AnyView>,
    focus_handle: FocusHandle,
}

impl Tab {
    pub fn new(_window: &mut Window, cx: &mut App) -> Self {
        let focus_handle = cx.focus_handle();
        Self {
            focus_handle,
            name: "".into(),
            panel: None,
        }
    }

    pub fn panel<S: TabPanel>(window: &mut Window, cx: &mut App) -> Entity<Self> {
        let name = S::title();
        let story = S::new_view(window, cx);

        let view = cx.new(|cx| {
            let mut story = Self::new(window, cx).set_panel(story.into());
            story.focus_handle = cx.focus_handle();
            story.name = name.into();
            story
        });

        view
    }

    pub fn set_panel(mut self, story: AnyView) -> Self {
        self.panel = Some(story);
        self
    }
}

impl Render for Tab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("panel-container")
            .size_full()
            .overflow_y_scroll()
            .track_focus(&self.focus_handle)
            // .on_action(cx.listener(Self::on_action_panel_info))
            // .on_action(cx.listener(Self::on_action_toggle_search))
            .when_some(self.panel.clone(), |this, panel| {
                this.child(
                    v_flex()
                        .id("panel-children")
                        .w_full()
                        .flex_1()
                        // .p(self.paddings)
                        .child(panel),
                )
            })
    }
}

// HttpRequestContent represents the content of an HTTP request.
//
pub struct ContentPanel {
    focus_handle: FocusHandle,
    tabs: Vec<Entity<Tab>>,
    session: Option<Rc<Session>>,
    active_tab_ix: usize,
}

impl ContentPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut App) -> Self {
        let tabs = vec![
            Tab::panel::<OverviewPanel>(window, cx),
            Tab::panel::<PayloadPanel>(window, cx),
        ];

        Self {
            focus_handle: cx.focus_handle(),
            session: None,
            tabs: tabs,
            active_tab_ix: 0,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn set_active_tab(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.active_tab_ix = ix;
        cx.notify();
    }
}

impl Render for ContentPanel {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let tab_names = self
            .tabs
            .iter()
            .map(|tab| tab.read(cx).name.clone())
            .collect::<Vec<_>>();

        let tab_panel = self.tabs.get(self.active_tab_ix).clone();

        v_flex()
            .bg(cx.theme().accent)
            .w_full()
            .child(h_flex().p_2().border_b_1().gap_2().child("brief info"))
            .child(
                TabBar::new("segmented")
                    .border_0()
                    .bg(cx.theme().accent)
                    .w_full()
                    .segmented()
                    // .with_size(self.size)
                    // .with_menu(self.menu)
                    .selected_index(self.active_tab_ix)
                    .on_click(cx.listener(|this, ix: &usize, window, cx| {
                        this.set_active_tab(*ix, window, cx);
                    }))
                    .children(tab_names),
                // .children(vec!["Overview", "Contents", "Summary", "Scripts"]),
            )
            .child(
                v_flex()
                    .id("content-container")
                    .size_full()
                    .overflow_y_scroll()
                    .track_focus(&self.focus_handle)
                    .when_some(tab_panel, |this, panel| this.child(panel.clone())),
            )
    }
}
