use gpui::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div, px,
};
use gpui_component::{
    Root,
    resizable::{h_resizable, resizable_panel},
    v_flex,
};

use crate::{
    service::Service,
    title_bar::{AppTitleBar, TitleBarEvent},
    ui::{
        content::ContentPanel,
        session_list_panel::{SessionPanel, SessionPanelEvent},
        status_bar::StatusBar,
    },
};
/// App主页, 包含整个App的主要框架
pub struct Home {
    title_bar: Entity<AppTitleBar>,
    session_panel: Entity<SessionPanel>,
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

        let session_panel = SessionPanel::view(window, cx);
        let status_bar = StatusBar::view(window, cx);
        let content_panel = ContentPanel::view(window, cx);

        let titlebar_subscription = cx.subscribe(
            &title_bar,
            |_this, _emitter, event: &TitleBarEvent, _cx| match event {
                TitleBarEvent::Connect => {
                    let service = Service::global_mut(_cx);
                    service.connect();
                    tracing::info!("Home received AppEvent::Connect from TitleBar");
                }
                TitleBarEvent::Disconnect => {
                    let service = Service::global_mut(_cx);
                    service.disconnect();
                    tracing::info!("Home received AppEvent::Disconnect from TitleBar");
                }
                TitleBarEvent::Close => {
                    tracing::info!("Home received AppEvent::Close from TitleBar");
                }
            },
        );

        let session_subscription = cx.subscribe(&session_panel, {
            let content_panel = content_panel.clone();
            move |_this, _emitter, event: &SessionPanelEvent, cx| match event {
                SessionPanelEvent::Selected(session) => {
                    let session = session.clone();
                    content_panel.update(cx, |panel, cx| {
                        panel.set_session(session, cx);
                    });
                }
            }
        });

        let focus_handle = cx.focus_handle();
        Self {
            title_bar,
            session_panel,
            content_panel,
            status_bar,
            focus_handle,
            _subscriptions: vec![session_subscription, titlebar_subscription],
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
