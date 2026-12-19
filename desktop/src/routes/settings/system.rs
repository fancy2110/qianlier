use super::*;
use commands::system_proxy as api;
use qianlier::service::system_proxy::SystemProxyStatus;

#[derive(Clone, Default)]
pub(super) struct Snapshot {
    pub(super) services: Vec<String>,
    pub(super) managed: Option<String>,
    pub(super) selected: Option<String>,
    pub(super) conflict: bool,
    pub(super) competing: bool,
    pub(super) stale: bool,
    pub(super) ready: bool,
    pub(super) port: u16,
}

impl Snapshot {
    fn from_status(status: SystemProxyStatus, port: u16) -> Self {
        let port = status.managed.as_ref().map_or(port, |m| m.web.port);
        let d = status.diagnostics;
        Self {
            services: status.services,
            managed: status.managed.map(|m| m.service),
            selected: d.selected_service,
            conflict: d.external_conflict,
            competing: d.competing_proxy,
            stale: d.recovery_stale,
            ready: d.endpoint_ready,
            port,
        }
    }

    pub(super) fn allows(&self, service: &str, port: u16) -> bool {
        self.ready
            && self.port == port
            && self.managed.is_none()
            && !self.stale
            && !self.competing
            && !self.conflict
            && self.selected.as_deref() == Some(service)
            && self.services.iter().any(|name| name == service)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Request {
    Read(Option<String>),
    Enable(String, u16),
    Restore,
}

async fn read(b: &Backend, service: Option<String>) -> Job<Snapshot> {
    let (status, port) = api::system_proxy_snapshot(service, &b.state).await?;
    Ok(Snapshot::from_status(status, port.unwrap_or_default()))
}

async fn execute(b: Arc<Backend>, request: Request, locale: Locale) -> Job<Snapshot> {
    match request {
        Request::Read(service) => read(&b, service).await,
        Request::Enable(service, port) => {
            let current = read(&b, Some(service.clone())).await?;
            if !current.allows(&service, port) {
                return Err(locale
                    .text(
                        "Proxy state changed. Refresh before enabling.",
                        "代理状态已变化，请刷新后再启用。",
                    )
                    .into());
            }
            let status = api::enable_for_listener(service.clone(), Some(port), &b.state).await?;
            let after = Snapshot::from_status(status, port);
            if after.managed.as_ref() != Some(&service) || after.stale {
                return Err(locale
                    .text(
                        "Could not verify the managed service. Check system settings.",
                        "无法确认接管状态，请检查系统设置。",
                    )
                    .into());
            }
            Ok(after)
        }
        Request::Restore => {
            api::disable_system_proxy(&b.state).await?;
            read(&b, None).await
        }
    }
}

#[derive(Default)]
pub(super) struct System {
    pub(super) snapshot: Option<Snapshot>,
    pub(super) selection: Option<String>,
    pub(super) error: Option<String>,
    revision: u64,
    pending: Option<Request>,
    #[cfg(test)]
    pub(super) fake: Option<Arc<dyn Fn(Request) -> Job<Snapshot> + Send + Sync>>,
}

impl System {
    pub(super) fn refresh(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        let service = s.pages.settings.system.selection.clone();
        Self::run(s, Request::Read(service), w, cx)
    }

    fn writing(&self) -> bool {
        matches!(self.pending, Some(Request::Enable(..) | Request::Restore))
    }

    fn finish(&mut self, revision: u64, result: Job<Snapshot>) {
        if self.revision != revision {
            return;
        }
        if matches!(self.pending, Some(Request::Restore)) {
            self.selection = None;
        }
        self.pending = None;
        match result {
            Ok(snapshot) => {
                if self
                    .selection
                    .as_ref()
                    .is_some_and(|name| !snapshot.services.contains(name))
                {
                    self.selection = None;
                }
                self.snapshot = Some(snapshot);
                self.error = None;
            }
            Err(error) => {
                self.error = Some(error);
                self.snapshot = None;
                self.selection = None;
            }
        }
    }

    fn run(s: &mut Workspace, request: Request, w: &mut Window, cx: &mut Cx) {
        let panel = &mut s.pages.settings.system;
        if panel.writing() || (panel.pending.is_some() && !matches!(request, Request::Read(_))) {
            return;
        }
        panel.revision += 1;
        let revision = panel.revision;
        panel.pending = Some(request.clone());
        panel.error = None;
        #[cfg(test)]
        let fake = panel.fake.clone();
        let b = s.backend.clone();
        let locale = s.locale();
        s.run(
            w,
            cx,
            async move {
                #[cfg(test)]
                if let Some(fake) = fake {
                    return Ok(fake(request));
                }
                Ok(execute(b, request, locale).await)
            },
            move |s, result, w, cx| {
                let panel = &mut s.pages.settings.system;
                if panel.revision != revision {
                    return;
                }
                panel.finish(revision, result);
                if let Some(error) = &panel.error {
                    notice(error.clone(), w, cx)
                }
            },
        );
        cx.notify();
    }

    pub(super) fn render(&self, s: &Workspace, cx: &mut Cx) -> Div {
        let busy = self.pending.is_some();
        let refresh = button("system-refresh", s.t("Refresh", "刷新"))
            .disabled(busy)
            .on_click(cx.listener(|s, _, w, cx| Self::refresh(s, w, cx)));
        let header = h_flex()
            .gap_3()
            .flex_wrap()
            .child(heading(s.t("macOS system proxy", "macOS 系统代理")))
            .child(refresh);
        let mut content = v_flex()
            .gap_3()
            .child(header)
            .when(busy, |v| v.child(s.t("Working…", "处理中…")))
            .when_some(self.error.as_ref(), |v, e| {
                v.child(div().text_color(cx.theme().danger).child(e.clone()))
            });
        let Some(snapshot) = &self.snapshot else {
            return content;
        };
        let running = s.status == "Running"
            && s.settings.network_mode == qianlier::settings::NetworkMode::Proxy;
        let mut services = h_flex().gap_3().flex_wrap();
        for service in &snapshot.services {
            let name = service.clone();
            services = services.child(
                Radio::new(format!("service-{service}"))
                    .label(service.clone())
                    .checked(self.selection.as_ref() == Some(service))
                    .disabled(self.writing() || snapshot.managed.is_some() || snapshot.stale)
                    .on_change(cx.listener(move |s, _, w, cx| {
                        s.pages.settings.system.selection = Some(name.clone());
                        Self::refresh(s, w, cx)
                    })),
            );
        }
        content = content
            .child(heading(s.t("Choose a network service", "选择网络服务")))
            .child(services);
        if busy {
            return content;
        }
        if let Some(name) = &snapshot.selected {
            content = content.child(hint(
                format!("{}  ·  {name}", s.t("Diagnostics", "诊断服务")),
                cx,
            ));
        }
        if snapshot.port != 0 {
            content = content.child(format!(
                "127.0.0.1:{}  ·  {}",
                snapshot.port,
                if running && snapshot.ready {
                    s.t("Listening", "正在监听")
                } else {
                    s.t("Not ready", "尚未就绪")
                }
            ));
        }
        if let Some(service) = snapshot
            .managed
            .as_ref()
            .or(snapshot.selected.as_ref().filter(|_| snapshot.stale))
        {
            content = content.child(format!(
                "{}  ·  {service}",
                s.t("Service to restore", "待恢复的服务")
            ));
        }
        for (show, en, zh) in [
            (
                snapshot.services.is_empty(),
                "No enabled network services.",
                "没有已启用的网络服务。",
            ),
            (
                running && snapshot.ready && snapshot.port != s.settings.http_port.unwrap_or(8080),
                "Using the running HTTP port. Saved changes apply on restart.",
                "当前使用运行中的 HTTP 端口，已保存的端口重启后生效。",
            ),
            (
                !running || !snapshot.ready,
                "Start the proxy, then refresh.",
                "请启动代理后刷新。",
            ),
            (
                snapshot.conflict,
                "External proxy detected. New settings will not be applied.",
                "检测到外部代理，不会应用新设置。",
            ),
            (
                snapshot.competing,
                "PAC or SOCKS is enabled. Resolve the conflict first.",
                "PAC 或 SOCKS 已启用，请先解决冲突。",
            ),
            (
                snapshot.stale,
                "Recovery state differs. Restore checks for external changes before writing.",
                "恢复快照与当前状态不一致。恢复前会核对外部更改。",
            ),
        ] {
            if show {
                content = content.child(div().text_color(cx.theme().warning).child(s.t(en, zh)))
            }
        }
        let enable = self
            .selection
            .as_ref()
            .filter(|name| running && snapshot.allows(name, snapshot.port))
            .map(|name| Request::Enable(name.clone(), snapshot.port));
        let help = s.t(
            "Both web proxies use the HTTP port via CONNECT. Enabling does not start the proxy. Stopping it leaves system preferences unchanged.",
            "两项网页代理共用 HTTP 端口，HTTPS 使用 CONNECT。启用不会启动代理，停止代理也不会更改系统偏好。",
        );
        content
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("system-enable")
                            .small()
                            .label(s.t("Enable for selection", "为所选服务启用"))
                            .disabled(busy || enable.is_none())
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if let Some(request) = enable.clone() {
                                    Self::run(s, request, w, cx)
                                }
                            })),
                    )
                    .child(
                        Button::new("system-restore")
                            .small()
                            .label(s.t("Restore original settings", "恢复原设置"))
                            .disabled(busy || (snapshot.managed.is_none() && !snapshot.stale))
                            .on_click(
                                cx.listener(|s, _, w, cx| Self::run(s, Request::Restore, w, cx)),
                            ),
                    ),
            )
            .child(hint(help, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Request, Snapshot, System};

    #[test]
    fn late_service_results_cannot_authorize_a_write() {
        let mut panel = System {
            revision: 2,
            pending: Some(Request::Read(Some("Ethernet".into()))),
            ..Default::default()
        };
        let mut status = Snapshot {
            selected: Some("Ethernet".into()),
            services: vec!["Wi-Fi".into(), "Ethernet".into()],
            port: 8080,
            ready: true,
            ..Default::default()
        };
        panel.finish(1, Ok(status.clone()));
        assert!(panel.snapshot.is_none() && panel.pending.is_some());
        assert!(!status.allows("Wi-Fi", 8080));
        assert!(!status.allows("Ethernet", 8888));
        for blocked in [
            Snapshot {
                stale: true,
                ..status.clone()
            },
            Snapshot {
                conflict: true,
                ..status.clone()
            },
            Snapshot {
                competing: true,
                ..status.clone()
            },
            Snapshot {
                managed: Some("Wi-Fi".into()),
                ..status.clone()
            },
            Snapshot {
                ready: false,
                ..status.clone()
            },
        ] {
            assert!(!blocked.allows("Ethernet", 8080));
        }
        status.conflict = true;
        panel.finish(2, Ok(status));
        panel.finish(1, Err("old failure".into()));
        assert!(panel.snapshot.unwrap().conflict && panel.error.is_none());
    }
}
