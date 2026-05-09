use std::rc::Rc;

use gpui::{div, ElementId, IntoElement, ParentElement, RenderOnce, SharedString, Styled};
use gpui_component::{h_flex, list::ListItem, ActiveTheme, IndexPath, Selectable};

use crate::model::traffic::TrafficRecord;

#[derive(IntoElement)]
pub struct TrafficItem {
    record: Rc<TrafficRecord>,
    base: ListItem,
    ix: IndexPath,
    selected: bool,
}

impl TrafficItem {
    pub(super) fn new(
        id: impl Into<ElementId>,
        record: Rc<TrafficRecord>,
        ix: IndexPath,
        selected: bool,
    ) -> Self {
        Self {
            record,
            base: ListItem::new(id),
            ix,
            selected,
        }
    }
}

impl Selectable for TrafficItem {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl RenderOnce for TrafficItem {
    fn render(self, _window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let title = if let Some(r) = self.record.as_proxy() {
            let status = r
                .response
                .as_ref()
                .map(|resp| resp.status_code.to_string())
                .unwrap_or_else(|| "…".to_string());
            let host = r.request.host.as_deref().unwrap_or("-");
            format!("{} {} [{}]", r.request.method, host, status)
        } else {
            self.record.title().to_string()
        };
        let bg = if self.is_selected() {
            cx.theme().secondary_active
        } else {
            cx.theme().secondary
        };

        let has_breakpoint =
            self.record.has_tag("breakpoint-request") || self.record.has_tag("breakpoint-response");

        let has_rewrite = self.record.has_tag("rewritten");

        let mut container = h_flex().gap_2().items_center().bg(bg).w_full();

        if has_breakpoint {
            container = container.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().warning)
                    .child(SharedString::from("⏸")),
            );
        }

        if has_rewrite {
            container = container.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().info)
                    .child(SharedString::from("✏")),
            );
        }

        container = container.child(div().child(title));
        container
    }
}
