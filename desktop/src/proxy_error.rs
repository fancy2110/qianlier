//! Command errors belong to the workspace, not the lifetime of a route or toast.
use super::*;
use gpui_kit::component::popover::Popover;
use qianlier::commands::proxy::ProxyStartError;
use std::io::ErrorKind;

pub(super) enum ProxyFailure {
    Start(ProxyStartError),
    Stop { port: Option<u16>, message: String },
}

impl ProxyFailure {
    pub(super) fn message(&self) -> &str {
        match self {
            Self::Start(error) => &error.message,
            Self::Stop { message, .. } => message,
        }
    }
}

pub(super) struct Issue {
    pub(super) summary: String,
    detail: String,
    recovery: &'static str,
}

impl Workspace {
    pub(super) fn proxy_issue(&self) -> Option<Issue> {
        let unreachable = self.unreachable_port().map(|port| {
            self.locale()
                .text(
                    &format!("The local check for HTTP port {port} failed."),
                    &format!("HTTP 端口 {port} 未通过本机连接检查。"),
                )
                .to_owned()
        });
        let issue = match &self.proxy_error {
            Some(ProxyFailure::Start(error)) => {
                if let Some(listener) = &error.listener {
                    let port = listener.address.port();
                    let (en, zh) = match listener.kind {
                        ErrorKind::AddrInUse => (
                            format!("Port {port} in use"),
                            format!("端口 {port} 已被占用"),
                        ),
                        ErrorKind::PermissionDenied => (
                            format!("Port {port} access denied"),
                            format!("无权监听端口 {port}"),
                        ),
                        _ => (
                            format!("Can’t bind port {port}"),
                            format!("无法监听端口 {port}"),
                        ),
                    };
                    Issue {
                        summary: self.locale().text(&en, &zh).into(),
                        detail: format!(
                            "{} · {} · {}",
                            self.t("Proxy start failed", "代理启动失败"),
                            listener.address,
                            listener.reason
                        ),
                        recovery: if listener.kind == ErrorKind::AddrInUse {
                            self.t("Free the port or choose another in Settings → Connection, then start again.",
                                "请释放该端口，或在“设置 → 连接”中更改端口，然后重新启动代理。")
                        } else {
                            self.t("Check local permissions and the ports in Settings → Connection, then start again.",
                                "请检查本机权限及“设置 → 连接”中的端口配置，然后重试。")
                        },
                    }
                } else {
                    Issue {
                        summary: self.t("Proxy start failed", "代理启动失败").into(),
                        detail: error.message.clone(),
                        recovery: self.t(
                            "Check the proxy settings and try starting again.",
                            "请检查代理设置后重新启动。",
                        ),
                    }
                }
            }
            Some(ProxyFailure::Stop { port, message }) => {
                let mut summary = self.t("Proxy stop failed", "代理停止失败").to_owned();
                if let Some(port) = port {
                    summary.push_str(&format!(" · {port}"));
                }
                let mut detail = message.clone();
                if let Some(probe) = unreachable {
                    detail.push_str(&format!("\n{probe}"));
                }
                Issue {
                    summary, detail,
                    recovery: self.t("Restore the system proxy in Settings before stopping again. The listener is still running.",
                        "监听仍在运行。请在设置中恢复系统代理后再停止。"),
                }
            }
            None => {
                let port = self.unreachable_port()?;
                Issue {
                    summary: self.locale().text(&format!("Port {port} unreachable"), &format!("端口 {port} 无法连接")).into(),
                    detail: unreachable?,
                    recovery: self.t("Refresh the system proxy diagnostics. If the check still fails, restart the proxy.",
                        "请刷新系统代理诊断。若仍无法连接，请重启代理。"),
                }
            }
        };
        Some(issue)
    }

    pub(super) fn error_popover(&self, issue: Issue, cx: &Cx) -> impl IntoElement + use<> {
        let retry =
            matches!(self.proxy_error, Some(ProxyFailure::Start(_))) && self.route == Route::Proxy;
        let trigger = Button::new("proxy-error")
            .track_focus(&self.menu_focus.proxy_error)
            .ghost()
            .small()
            .h_6()
            .px_1()
            .text_color(cx.theme().danger)
            .icon(ui::icon(ui::Glyph::CircleAlert))
            .label(issue.summary.clone())
            .accessibility_label(format!(
                "{} · {}",
                issue.summary,
                self.t("Show details", "查看详情")
            ))
            .aria_expanded(self.proxy_error_open);
        let action = if retry {
            button("proxy-retry", self.t("Retry", "重试"))
                .disabled(!self.can_toggle(cx))
                .on_click(cx.listener(|s, _, w, cx| {
                    s.proxy_error_open = false;
                    s.dispatch(DesktopCommand::Start, w, cx);
                }))
        } else {
            let start = matches!(self.proxy_error, Some(ProxyFailure::Start(_)));
            button(
                "proxy-diagnostics",
                if start {
                    self.t("Proxy", "代理")
                } else {
                    self.t("Diagnostics…", "系统代理诊断…")
                },
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                s.proxy_error_open = false;
                if start {
                    s.navigate(Route::Proxy, w, cx);
                } else {
                    s.open_system_proxy(w, cx);
                }
            }))
        };
        Popover::new("proxy-error-details")
            .anchor(Anchor::BottomRight)
            .trigger(trigger)
            .open(self.proxy_error_open)
            .on_open_change(cx.listener(|s, open, w, cx| {
                if *open {
                    s.dismiss_pickers();
                } else if w.last_input_was_keyboard() {
                    w.focus(&s.menu_focus.proxy_error, cx);
                }
                s.proxy_error_open = *open;
                cx.notify();
            }))
            .child(
                v_flex()
                    .w_80()
                    .text_xs()
                    .gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(issue.summary))
                    .child(div().max_h_24().overflow_y_scrollbar().child(issue.detail))
                    .child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(issue.recovery),
                    )
                    .child(h_flex().justify_end().child(action)),
            )
    }
}
