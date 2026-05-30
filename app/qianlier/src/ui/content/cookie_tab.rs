use std::rc::Rc;

use gpui::{
    self, div, px, App, AppContext as _, Context, Entity, FocusHandle, Focusable, FontWeight,
    IntoElement, ParentElement, Render, SharedString, Styled, Window,
};
use gpui_component::{h_flex, v_flex, ActiveTheme as _};

use crate::model::traffic::TrafficRecord;
use proxy::cookie::{parse_cookie_header, parse_set_cookie};

pub(super) struct CookiePanel {
    focus_handle: FocusHandle,
    record: Option<Rc<TrafficRecord>>,
}

impl CookiePanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            record: None,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    pub fn set_record(&mut self, record: Rc<TrafficRecord>) {
        self.record = Some(record);
    }
}

impl Focusable for CookiePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn section_header(title: &str, cx: &Context<CookiePanel>) -> impl IntoElement {
    div()
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .text_color(cx.theme().foreground)
        .child(SharedString::from(title.to_owned()))
}

fn cookie_row(name: &str, value: &str, cx: &Context<CookiePanel>) -> impl IntoElement {
    h_flex()
        .gap_2()
        .items_center()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .font_family("monospace")
                .text_color(cx.theme().info)
                .w(px(120.))
                .child(SharedString::from(name.to_owned())),
        )
        .child(
            div()
                .text_xs()
                .font_family("monospace")
                .text_color(cx.theme().foreground)
                .child(SharedString::from(value.to_owned())),
        )
}

fn attr_row(label: &str, value: &str, cx: &Context<CookiePanel>) -> impl IntoElement {
    h_flex()
        .gap_2()
        .items_center()
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .w(px(80.))
                .child(SharedString::from(label.to_owned())),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().foreground)
                .child(SharedString::from(value.to_owned())),
        )
}

impl Render for CookiePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let record = self.record.as_ref().and_then(|r| r.as_proxy());
        let mut items: Vec<gpui::AnyElement> = Vec::new();

        if let Some(r) = record {
            let req_headers = &r.request.headers;
            let resp_headers = r.response.as_ref().map(|resp| &resp.headers);

            let request_cookies: Vec<_> = req_headers
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case("cookie"))
                .flat_map(|(_, values)| values.iter().flat_map(|v| parse_cookie_header(v)))
                .collect();

            let response_cookies: Vec<_> = resp_headers
                .iter()
                .flat_map(|h| {
                    h.iter()
                        .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
                        .flat_map(|(_, values)| values.iter().flat_map(|v| parse_set_cookie(v)))
                })
                .collect();

            if !request_cookies.is_empty() {
                items.push(div().into_any_element());
                items.push(section_header("Request Cookies", cx).into_any_element());
                for (name, value) in &request_cookies {
                    items.push(cookie_row(name, value, cx).into_any_element());
                }
            }

            if !response_cookies.is_empty() {
                items.push(div().into_any_element());
                items.push(section_header("Response Cookies (Set-Cookie)", cx).into_any_element());
                for cookie in &response_cookies {
                    items.push(cookie_row(&cookie.name, &cookie.value, cx).into_any_element());
                    if let Some(ref domain) = cookie.domain {
                        items.push(attr_row("Domain", domain, cx).into_any_element());
                    }
                    if let Some(ref path) = cookie.path {
                        items.push(attr_row("Path", path, cx).into_any_element());
                    }
                    if let Some(ref expires) = cookie.expires {
                        items.push(attr_row("Expires", expires, cx).into_any_element());
                    }
                    if let Some(max_age) = cookie.max_age {
                        items.push(
                            attr_row("Max-Age", &format!("{}s", max_age), cx).into_any_element(),
                        );
                    }
                    let flags = format!(
                        "{}{}{}",
                        if cookie.http_only { "HttpOnly " } else { "" },
                        if cookie.secure { "Secure " } else { "" },
                        cookie.same_site.as_deref().unwrap_or("")
                    );
                    if !flags.trim().is_empty() {
                        items.push(attr_row("Flags", flags.trim(), cx).into_any_element());
                    }
                    items.push(div().h(px(4.)).into_any_element());
                }
            }

            if request_cookies.is_empty() && response_cookies.is_empty() {
                items.push(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .p_4()
                        .child("No cookies found in this request/response.")
                        .into_any_element(),
                );
            }
        } else {
            items.push(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .p_4()
                    .child("Select a record to view cookies.")
                    .into_any_element(),
            );
        }

        v_flex().p_4().size_full().gap_4().children(items)
    }
}
