use gpui::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, Styled as _, Subscription, Window, div, px,
};
use gpui_component::{
    Root,
    resizable::{h_resizable, resizable_panel},
    v_flex,
};

use crate::{
    title_bar::AppTitleBar,
    ui::{
        content::ContentPanel,
        session_list_panel::{TrafficPanel, TrafficPanelEvent},
        status_bar::StatusBar,
        toolbar::{ToolBar, ToolBarEvent},
    },
};
/// App主页, 包含整个App的主要框架
pub struct Home {
    title_bar: Entity<AppTitleBar>,
    toolbar: Entity<ToolBar>,
    session_panel: Entity<TrafficPanel>,
    content_panel: Entity<ContentPanel>,
    status_bar: Entity<StatusBar>,
    pub focus_handle: gpui::FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Home {
    pub fn new(
        title: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title_bar = cx.new(|cx| AppTitleBar::new(title, window, cx));

        let toolbar = cx.new(|cx| ToolBar::new(window, cx));
        let session_panel = TrafficPanel::view(window, cx);
        let status_bar = StatusBar::view(window, cx);
        let content_panel = ContentPanel::view(window, cx);

        let session_subscription = cx.subscribe(&session_panel, {
            let content_panel = content_panel.clone();
            move |_this, _emitter, event: &TrafficPanelEvent, cx| match event {
                TrafficPanelEvent::Selected(record) => {
                    let record = record.clone();
                    content_panel.update(cx, |panel, cx| {
                        panel.set_record(record, cx);
                    });
                }
                TrafficPanelEvent::Cleared => {
                    content_panel.update(cx, |panel, cx| {
                        panel.clear_record(cx);
                    });
                }
            }
        });

        let toolbar_subscription = cx.subscribe(&toolbar, {
            let session_panel = session_panel.clone();
            let content_panel = content_panel.clone();
            move |_this, _emitter, event: &ToolBarEvent, cx| {
                match event {
                    ToolBarEvent::SearchChanged(query) => {
                        let host = if query.is_empty() { None } else { Some(query.clone()) };
                        session_panel.update(cx, |panel, cx| {
                            panel.set_host_search(host, cx);
                        });
                    }
                    ToolBarEvent::Clear => {
                        session_panel.update(cx, |panel, cx| {
                            panel.clear_selection(cx);
                        });
                        content_panel.update(cx, |panel, cx| {
                            panel.clear_record(cx);
                        });
                    }
                    _ => {}
                }
            }
        });

        let focus_handle = cx.focus_handle();
        Self {
            title_bar,
            toolbar,
            session_panel,
            content_panel,
            status_bar,
            focus_handle,
            _subscriptions: vec![session_subscription, toolbar_subscription],
        }
    }

    fn render_content(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .h_full()
            .overflow_x_hidden()
            .child(
                h_resizable("proxy-container")
                    .child(
                        resizable_panel()
                            .size(px(255.))
                            .size_range(px(200.)..px(320.))
                            .child(self.session_panel.clone()),
                    )
                    .child(self.content_panel.clone().into_any_element()),
            )
            .child(div().flex_1().child(self.status_bar.clone()))
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dialog_layer = Root::render_dialog_layer(window, cx);
        let sheet_layer = Root::render_sheet_layer(window, cx);
        let notification_layer = Root::render_notification_layer(window, cx);
        div().size_full().child(
            v_flex()
                .size_full()
                .child(self.title_bar.clone())
                .child(self.toolbar.clone())
                .child(
                    div()
                        .track_focus(&self.focus_handle)
                        .flex_1()
                        .overflow_hidden()
                        .child(self.render_content(window, cx)),
                )
                .children(sheet_layer)
                .children(dialog_layer)
                .children(notification_layer),
        )
    }
}
