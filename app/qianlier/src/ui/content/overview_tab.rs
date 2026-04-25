use std::rc::Rc;

use gpui::*;
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Render,
    Styled, Window,
};
use gpui_component::{
    description_list::{DescriptionItem, DescriptionList},
    v_flex, ActiveTheme as _,
};

use crate::model::Session;

pub(super) struct OverviewPanel {
    focus_handle: FocusHandle,
    session: Option<Rc<Session>>,
}

impl OverviewPanel {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            session: None,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    pub fn set_session(&mut self, session: Rc<Session>) {
        self.session = Some(session);
    }

    fn build_items(&self) -> Vec<DescriptionItem> {
        let Some(ref session) = self.session else {
            return vec![DescriptionItem::new("Status")
                .value("No session selected".to_string())
                .span(3)];
        };

        match session.traffic_record() {
            Some(record) => {
                let status = record
                    .response
                    .as_ref()
                    .map(|r| format!("{} {}", r.status_code, r.status_text))
                    .unwrap_or_else(|| "Pending".to_string());

                let tls = if record.metadata.tls_enabled {
                    record
                        .metadata
                        .tls_version
                        .clone()
                        .unwrap_or_else(|| "TLS".to_string())
                } else {
                    "No".to_string()
                };

                let duration = record
                    .timing
                    .total_duration_ms
                    .map(|d| format!("{}ms", d))
                    .unwrap_or_else(|| "—".to_string());

                let size = record
                    .response
                    .as_ref()
                    .and_then(|r| r.content_length)
                    .map(format_size)
                    .unwrap_or_else(|| "—".to_string());

                let tags_str = if record.metadata.tags.is_empty() {
                    "—".to_string()
                } else {
                    record.metadata.tags.join(", ")
                };

                vec![
                    DescriptionItem::new("Method")
                        .value(record.request.method.clone())
                        .span(1),
                    DescriptionItem::new("Status").value(status).span(1),
                    DescriptionItem::new("Version")
                        .value(record.metadata.http_version.clone())
                        .span(1),
                    DescriptionItem::new("Host")
                        .value(record.request.host.clone().unwrap_or_default())
                        .span(2),
                    DescriptionItem::new("Duration").value(duration).span(1),
                    DescriptionItem::new("Path")
                        .value(record.request.path.clone())
                        .span(2),
                    DescriptionItem::new("Size").value(size).span(1),
                    DescriptionItem::new("TLS").value(tls).span(2),
                    DescriptionItem::new("Client")
                        .value(record.metadata.client_addr.clone())
                        .span(1),
                    DescriptionItem::new("URI")
                        .value(record.request.uri.clone())
                        .span(3),
                    DescriptionItem::new("Content-Type")
                        .value(
                            record
                                .response
                                .as_ref()
                                .and_then(|r| r.content_type.clone())
                                .unwrap_or_else(|| "—".to_string()),
                        )
                        .span(2),
                    DescriptionItem::new("Tags").value(tags_str).span(1),
                ]
            }
            None => {
                vec![
                    DescriptionItem::new("Title")
                        .value(session.title().to_string())
                        .span(2),
                    DescriptionItem::new("Protocol")
                        .value(session.protocol_name().to_string())
                        .span(1),
                ]
            }
        }
    }
}

fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

impl Focusable for OverviewPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for OverviewPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self.build_items();

        v_flex()
            .id("overview_list")
            .p_4()
            .size_full()
            .gap_2()
            .child(
                DescriptionList::new()
                    .columns(3)
                    .bordered(true)
                    .children(items),
            )
    }
}
