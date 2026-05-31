use gpui::*;
use gpui_component::{
    resizable::{h_resizable, resizable_panel},
    v_flex,
};

use crate::ui::{
    content::ContentPanel,
    session_list_panel::{TrafficPanel, TrafficPanelEvent},
};

/// Proxy mode: resizable sidebar (session list) + content detail panel.
pub struct ProxyPanel {
    focus_handle: FocusHandle,
    session_panel: Entity<TrafficPanel>,
    content_panel: Entity<ContentPanel>,
    _subscriptions: Vec<Subscription>,
}

impl ProxyPanel {
    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let session_panel = TrafficPanel::view(window, cx);
            let content_panel = ContentPanel::view(window, cx);

            let sel_sub = cx.subscribe(&session_panel, {
                let cp = content_panel.clone();
                move |_, _, event: &TrafficPanelEvent, cx| match event {
                    TrafficPanelEvent::Selected(record) => {
                        cp.update(cx, |panel, cx| panel.set_record(record.clone(), cx));
                    }
                    TrafficPanelEvent::Cleared => {}
                }
            });

            Self {
                focus_handle: cx.focus_handle(),
                session_panel,
                content_panel,
                _subscriptions: vec![sel_sub],
            }
        })
    }
}

impl Focusable for ProxyPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ProxyPanel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex().size_full().child(
            h_resizable("proxy-resizable")
                .child(
                    resizable_panel()
                        .size(px(255.))
                        .size_range(px(200.)..px(320.))
                        .child(self.session_panel.clone()),
                )
                .child(
                    resizable_panel()
                        .child(self.content_panel.clone().into_any_element()),
                ),
        )
    }
}
