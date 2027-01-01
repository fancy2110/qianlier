//! Commands and probes have different lifetimes. A diagnostic refresh never
//! completes a pending command or clears an unrelated failure.
use super::*;
use qianlier::commands::proxy::ProxyStartError;
use std::io::ErrorKind;

pub(super) enum ProxyFailure {
    Start(ProxyStartError),
    Stop { port: Option<u16>, message: String },
}

impl Workspace {
    pub(super) fn proxy_failure(&mut self, failure: ProxyFailure, w: &mut Window, cx: &mut Cx) {
        let issue = match failure {
            ProxyFailure::Start(error) => {
                let reason = safe_reason(&error.message);
                cx.emit(WorkspaceEvent::Notice(error.message));
                if let Some(listener) = error.listener {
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
                    let issue = Issue::localized(Fault::Start, en, zh)
                        .detail(format!("{} · {}", listener.address, listener.reason));
                    if listener.kind == ErrorKind::AddrInUse {
                        issue.guidance("Free the port or choose another in Settings → Connection, then start again.",
                                "请释放该端口，或在“设置 → 连接”中更改端口，然后重新启动代理。")
                    } else {
                        issue.guidance("Check local permissions and the ports in Settings → Connection, then start again.",
                                "请检查本机权限及“设置 → 连接”中的端口配置，然后重试。")
                    }
                } else {
                    Issue::localized(Fault::Start, "Proxy start failed", "代理启动失败")
                        .detail(reason)
                        .guidance(
                            "Check the proxy settings and try starting again.",
                            "请检查代理设置后重新启动。",
                        )
                }
            }
            ProxyFailure::Stop { port, message } => {
                let suffix = port.map(|p| format!(" · {p}")).unwrap_or_default();
                let reason = safe_reason(&message);
                cx.emit(WorkspaceEvent::Notice(message));
                self.system_failure(w, cx);
                Issue::localized(Fault::Stop, format!("Proxy stop failed{suffix}"),format!("代理停止失败{suffix}")).detail(reason).guidance("Restore the system proxy before stopping again. The listener is still running.",
                        "监听仍在运行。请恢复系统代理后再停止。")
            }
        };
        self.publish(issue, w, cx);
    }

    pub(super) fn recovery(&self, fault: Fault, cx: &Cx) -> Option<Div> {
        let actions = h_flex().justify_end().gap_1().mt_1();
        let retry = self.t("Retry", "重试");
        let actions = match fault {
            Fault::Start | Fault::Capture => {
                let proxy = fault == Fault::Start;
                let target = if proxy { Route::Proxy } else { Route::Capture };
                let actions = actions.when(proxy, |v| {
                    v.child(
                        button("proxy-ports", self.t("Connection…", "连接设置…"))
                            .on_click(cx.listener(|s, _, w, cx| s.open_connection_settings(w, cx))),
                    )
                });
                if self.route != target {
                    actions.child(
                        Button::new(("notification-route", fault as usize))
                            .ghost()
                            .small()
                            .label(if proxy {
                                self.t("Proxy", "代理")
                            } else {
                                self.t("Capture", "抓包")
                            })
                            .disabled(self.transitioning() || self.status == "Running")
                            .on_click(cx.listener(move |s, _, w, cx| s.navigate(target, w, cx))),
                    )
                } else {
                    let enabled = if proxy {
                        self.can_toggle_proxy()
                    } else {
                        self.can_toggle(cx)
                    };
                    actions.child(
                        button("proxy-retry", retry)
                            .disabled(!enabled || self.status == "Running")
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if s.route != target || s.status == "Running" {
                                    return;
                                }
                                let allowed = if proxy {
                                    s.can_toggle_proxy()
                                } else {
                                    s.can_toggle(cx)
                                };
                                if !allowed {
                                    return;
                                }
                                s.show_notifications(false, w, cx);
                                if proxy {
                                    s.toggle_proxy(w, cx);
                                } else {
                                    s.toggle_capture(w, cx);
                                }
                            })),
                    )
                }
            }
            Fault::Stop
            | Fault::Probe
            | Fault::SystemRead
            | Fault::Enable
            | Fault::Restore
            | Fault::Network => self.system_recovery(actions, fault, cx),
            Fault::Certificate => actions.child(
                button("notification-ca", self.t("Certificate…", "证书…"))
                    .on_click(cx.listener(|s, _, w, cx| s.open_certificate_settings(w, cx))),
            ),
            Fault::Devices
            | Fault::Gateway
            | Fault::DeviceSave
            | Fault::Vpn
            | Fault::Interfaces => {
                let target = match fault {
                    Fault::Vpn => Route::Vpn,
                    Fault::Interfaces => Route::Capture,
                    _ => Route::Devices,
                };
                actions.child(
                    Button::new(("notice-review", fault as usize))
                        .ghost()
                        .small()
                        .label(if self.route == target {
                            self.t("Refresh", "刷新")
                        } else {
                            self.t("Review", "查看")
                        })
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.show_notifications(false, w, cx);
                            s.navigate(target, w, cx);
                        })),
                )
            }
            Fault::Clear | Fault::Event => return None,
        };
        Some(actions)
    }
}
