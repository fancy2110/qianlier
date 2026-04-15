use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext, Context, Element, Entity, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder, px,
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
            .when_some(self.panel.clone(), |this, panel| {
                this.child(v_flex().id("panel-children").w_full().flex_1().child(panel))
            })
    }
}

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
            tabs,
            active_tab_ix: 0,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    /// Called by Home when SessionPanel emits a Selected event.
    pub fn set_session(&mut self, session: Rc<Session>, cx: &mut Context<Self>) {
        self.session = Some(session);
        cx.notify();
    }

    fn set_active_tab(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.active_tab_ix = ix;
        cx.notify();
    }

    fn render_session_header(&self, cx: &Context<Self>) -> impl IntoElement {
        match &self.session {
            Some(session) => {
                let protocol = session.protocol_name();
                let title = session.title();

                h_flex()
                    .p_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .px_2()
                            .py(px(2.))
                            .rounded(cx.theme().radius)
                            .bg(cx.theme().accent)
                            .text_color(cx.theme().accent_foreground)
                            .text_xs()
                            .child(protocol.to_string()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().foreground)
                            .child(title.to_string()),
                    )
            }
            None => h_flex()
                .p_2()
                .border_b_1()
                .border_color(cx.theme().border)
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Select a session to view details"),
                ),
        }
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
            .child(self.render_session_header(cx))
            .child(
                TabBar::new("segmented")
                    .border_0()
                    .bg(cx.theme().accent)
                    .w_full()
                    .segmented()
                    .selected_index(self.active_tab_ix)
                    .on_click(cx.listener(|this, ix: &usize, window, cx| {
                        this.set_active_tab(*ix, window, cx);
                    }))
                    .children(tab_names),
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
