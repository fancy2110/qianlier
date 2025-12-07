use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    Subscription, Window, div, px,
};
use gpui_component::{
    resizable::{h_resizable, resizable_panel},
    v_flex,
};

use crate::ui::{content::ContentPanel, session_list_panel::SessionPanel, status_bar::StatusBar};
/// App主页, 包含整个App的主要框架
pub struct Home {
    session_panel: Entity<SessionPanel>,
    content_panel: Entity<ContentPanel>,
    status_bar: Entity<StatusBar>,
    _subscriptions: Vec<Subscription>,
}

impl Home {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _subscriptions = vec![];

        let session_panel = SessionPanel::view(window, cx);
        let status_bar = StatusBar::view(window, cx);
        let content_panel = ContentPanel::view(window, cx);

        Self {
            session_panel,
            status_bar,
            content_panel,
            _subscriptions,
        }
    }

    fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }
}

impl Render for Home {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .h_full()
            .overflow_x_hidden()
            .child(
                h_resizable("proxy-container")
                    // .with_state(&self.filter_state.clone())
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
