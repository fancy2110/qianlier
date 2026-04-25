use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext, Context, Element, Entity, FocusHandle, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{ActiveTheme as _, h_flex, tab::TabBar, v_flex};

use crate::{
    model::Session,
    ui::content::{overview_tab::OverviewPanel, payload_tab::PayloadPanel},
};

pub mod http_request_content;
pub mod overview_tab;
pub mod payload_tab;

pub struct ContentPanel {
    focus_handle: FocusHandle,
    tab_names: Vec<SharedString>,
    overview_panel: Entity<OverviewPanel>,
    payload_panel: Entity<PayloadPanel>,
    session: Option<Rc<Session>>,
    active_tab_ix: usize,
}

impl ContentPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut App) -> Self {
        let overview_panel = OverviewPanel::view(window, cx);
        let payload_panel = PayloadPanel::view(window, cx);

        Self {
            focus_handle: cx.focus_handle(),
            session: None,
            tab_names: vec!["Overview".into(), "Payload".into()],
            overview_panel,
            payload_panel,
            active_tab_ix: 0,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    pub fn set_session(&mut self, session: Rc<Session>, cx: &mut Context<Self>) {
        self.session = Some(session.clone());
        self.overview_panel.update(cx, |panel, _cx| {
            panel.set_session(session.clone());
        });
        self.payload_panel.update(cx, |panel, _cx| {
            panel.set_session(session);
        });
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
        let panel_content: AnyView = match self.active_tab_ix {
            0 => self.overview_panel.clone().into(),
            1 => self.payload_panel.clone().into(),
            _ => self.overview_panel.clone().into(),
        };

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
                    .children(self.tab_names.clone()),
            )
            .child(
                v_flex()
                    .id("content-container")
                    .size_full()
                    .overflow_y_scroll()
                    .track_focus(&self.focus_handle)
                    .child(panel_content),
            )
    }
}
