use super::*;
use commands::system_proxy as api;
use gpui_kit::component::Icon;
use qianlier::service::system_proxy::SystemProxyStatus;

#[derive(Clone, Default)]
pub(super) struct Snapshot {
    pub(super) services: Vec<String>,
    pub(super) managed: Option<String>,
    pub(super) selected: Option<String>,
    pub(super) conflict: bool,
    pub(super) competing: bool,
    pub(super) stale: bool,
    pub(super) managed_mismatch: bool,
    // None while a listener change has invalidated the previous probe.
    pub(super) ready: Option<bool>,
    pub(super) port: u16,
}

impl Snapshot {
    fn from_status(status: SystemProxyStatus, port: u16) -> Self {
        let d = status.diagnostics;
        // The manager probes the managed endpoint when present. The command
        // also reports false for a slot mismatch, without probing this port.
        let managed_mismatch = status
            .managed
            .as_ref()
            .is_some_and(|m| m.web.port != port || m.secure_web.port != port);
        Self {
            services: status.services,
            managed: status.managed.map(|m| m.service),
            selected: d.selected_service,
            conflict: d.external_conflict,
            competing: d.competing_proxy,
            stale: d.recovery_stale,
            managed_mismatch,
            ready: (!managed_mismatch).then_some(d.endpoint_ready),
            port,
        }
    }

    pub(super) fn allows(&self, service: &str, port: u16) -> bool {
        self.ready == Some(true)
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
            if after.managed.as_ref() != Some(&service) || after.stale || after.ready != Some(true)
            {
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
    confirming: bool,
    unreachable: Option<u16>,
    restore_failed: bool,
    menu_open: bool,
    cursor: usize,
    scroll: ScrollHandle,
    reread: bool,
    last_read: Option<std::time::Instant>,
    pending: Option<Request>,
    #[cfg(test)]
    pub(super) fake: Option<Arc<dyn Fn(Request) -> Job<Snapshot> + Send + Sync>>,
}

impl System {
    pub(super) fn refresh(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        let service = s.pages.settings.system.selection.clone();
        Self::run(s, Request::Read(service), w, cx)
    }

    fn invalidate_listener(&mut self) {
        // Keep the service list, conflicts and recovery actions. Readiness belongs
        // to one launch, even if a restart reuses exactly the same port.
        if let Some(snapshot) = &mut self.snapshot {
            snapshot.ready = None;
        }
        if matches!(self.pending, Some(Request::Read(_))) {
            self.revision += 1;
            self.pending = None;
        }
    }

    fn record_probe(&mut self, snapshot: &Snapshot, live: Option<u16>) {
        if !snapshot.managed_mismatch && live == Some(snapshot.port) {
            self.unreachable = match snapshot.ready {
                Some(true) => None,
                Some(false) => live,
                None => self.unreachable,
            };
        }
    }

    fn writing(&self) -> bool {
        matches!(self.pending, Some(Request::Enable(..) | Request::Restore))
    }

    fn finish(&mut self, revision: u64, result: Job<Snapshot>, live: Option<u16>) {
        if self.revision != revision {
            return;
        }
        if matches!(self.pending, Some(Request::Restore)) {
            self.selection = None;
            self.restore_failed |= result.is_err();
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
                if snapshot.managed.is_some() || snapshot.stale {
                    self.selection = snapshot.selected.clone();
                } else {
                    self.restore_failed = false;
                }
                self.record_probe(&snapshot, live);
                self.snapshot = Some(snapshot);
                if !self.restore_failed {
                    self.error = None;
                }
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
        if panel.confirming || panel.writing() {
            panel.reread |= matches!(request, Request::Read(_));
            return;
        }
        if panel.pending.is_some() && !matches!(request, Request::Read(_)) {
            return;
        }
        panel.revision += 1;
        let revision = panel.revision;
        panel.pending = Some(request.clone());
        panel.last_read = Some(std::time::Instant::now());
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
                    return Ok((fake(request), None));
                }
                let target = match &request {
                    Request::Read(None) => None,
                    Request::Read(Some(_)) | Request::Restore => Some(None),
                    Request::Enable(service, _) => Some(Some(service.clone())),
                };
                let result = execute(b.clone(), request, locale).await;
                if let (Err(error), Some(service)) = (&result, target) {
                    // A failed write may still have changed one or more OS slots.
                    return Ok((read(&b, service).await, Some(error.clone())));
                }
                Ok((result, None))
            },
            move |s, (result, failure), w, cx| {
                let panel = &mut s.pages.settings.system;
                if panel.revision != revision {
                    return;
                }
                let fault = match panel.pending {
                    Some(Request::Enable(..)) => Fault::Enable,
                    Some(Request::Restore) => Fault::Restore,
                    _ => Fault::SystemRead,
                };
                let failed = failure
                    .as_deref()
                    .or_else(|| result.as_ref().err().map(String::as_str))
                    .map(safe_reason);
                let read_failed = result.is_err();
                if failure.is_some() && matches!(panel.pending, Some(Request::Restore)) {
                    panel.restore_failed = true;
                    panel.error = None;
                }
                let restored = matches!(panel.pending, Some(Request::Restore))
                    && failure.is_none()
                    && result
                        .as_ref()
                        .is_ok_and(|v| v.managed.is_none() && !v.stale);
                panel.finish(
                    revision,
                    result,
                    s.running.and_then(|r| r.ports).map(|p| p.0),
                );
                if let Some(error) = failure {
                    panel.error = Some(match panel.error.take() {
                        Some(read) => format!("{error} · {read}"),
                        None => error,
                    });
                }
                let reread = std::mem::take(&mut panel.reread);
                if let Some(reason) = failed {
                    let (en, zh) = match fault {
                        Fault::Enable => ("Couldn’t enable the system proxy", "接管系统代理失败"),
                        Fault::Restore => ("Couldn’t restore the system proxy", "恢复系统代理失败"),
                        _ => ("Couldn’t read network services", "无法读取网络服务"),
                    };
                    let issue = Issue::localized(fault, en, zh).detail(reason);
                    if fault == Fault::SystemRead {
                        s.observe_fault(issue, w, cx);
                    } else {
                        s.publish(issue, w, cx);
                    }
                } else if fault == Fault::Enable {
                    s.resolve(Fault::Enable, w, cx);
                }
                if restored {
                    s.resolve(Fault::Restore, w, cx);
                    s.resolve(Fault::Stop, w, cx);
                }
                if !read_failed {
                    s.resolve(Fault::SystemRead, w, cx);
                    s.observe_network(w, cx);
                }
                if reread {
                    Self::refresh(s, w, cx);
                }
            },
        );
        cx.notify();
    }

    fn confirm_enable(s: &mut Workspace, request: Request, w: &mut Window, cx: &mut Cx) {
        let Request::Enable(service, port) = &request else {
            return;
        };
        let panel = &mut s.pages.settings.system;
        if panel.confirming || panel.pending.is_some() {
            return;
        }
        panel.confirming = true;
        cx.notify();
        let question = format!(
            "{} · {service} → 127.0.0.1:{port}",
            s.t("Enable system proxy?", "启用系统代理？")
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            &question,
            Some(s.t("Route HTTP and HTTPS through this listener until you turn it off or stop the proxy.",
                     "HTTP 和 HTTPS 将经此端口转发。关闭接管或停止代理时恢复原设置。")),
            &[s.t("Cancel", "取消"), s.t("Enable", "启用")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let accepted = answer.await == Ok(1);
            if let Err(error) = this.update_in(cx, |s, w, cx| {
                let panel = &mut s.pages.settings.system;
                panel.confirming = false;
                if std::mem::take(&mut panel.reread) {
                    Self::refresh(s, w, cx);
                } else if accepted {
                    Self::run(s, request, w, cx);
                }
                cx.notify();
            }) {
                eprintln!("System proxy confirmation closed: {error}");
            }
        })
        .detach();
    }

    pub(super) fn render(&self, s: &Workspace, cx: &mut Cx) -> Div {
        let busy = self.pending.is_some() || self.confirming || s.proxy_pending.is_some();
        let refresh = ui::icon_button(
            "system-refresh",
            ui::Glyph::RefreshCw,
            s.t("Refresh network services", "刷新网络服务"),
        )
        .disabled(busy)
        .on_click(cx.listener(|s, _, w, cx| Self::refresh(s, w, cx)));
        let header = h_flex()
            .gap_3()
            .flex_wrap()
            .child(heading(s.t("macOS network service", "macOS 网络服务")))
            .child(div().flex_1())
            .child(refresh);
        let mut content = v_flex()
            .gap_3()
            .child(header)
            .when(
                busy && (self.snapshot.is_none() || self.writing() || self.confirming),
                |v| v.child(s.t("Working…", "处理中…")),
            )
            .when_some(self.error.as_deref(), |v, error| {
                let text = div()
                    .id("system-error")
                    .text_color(cx.theme().danger)
                    .child(error.to_owned());
                #[cfg(test)]
                let text = gpui_kit::test::TestSupportExt::test_support(text);
                v.child(text)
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
                    .disabled(
                        self.selection.as_ref() == Some(service)
                            || self.confirming
                            || self.writing()
                            || snapshot.managed.is_some()
                            || snapshot.stale,
                    )
                    .on_change(cx.listener(move |s, _, w, cx| {
                        s.pages.settings.system.selection = Some(name.clone());
                        Self::refresh(s, w, cx)
                    })),
            );
        }
        content = content.child(services);
        if self.selection.is_none()
            && !snapshot.services.is_empty()
            && snapshot.managed.is_none()
            && !snapshot.stale
        {
            content = content.child(hint(
                s.t(
                    "Select a service to enable the proxy.",
                    "选择网络服务后可启用代理。",
                ),
                cx,
            ));
        }
        if let Some(name) = &snapshot.selected
            && self.selection.as_ref() != Some(name)
            && !snapshot.stale
            && snapshot.managed.is_none()
        {
            content = content.child(hint(
                format!("{}  ·  {name}", s.t("Diagnostics", "诊断服务")),
                cx,
            ));
        }
        if snapshot.port != 0 && snapshot.ready.is_some() {
            let listening = running && snapshot.ready == Some(true);
            content = content.child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(format!("127.0.0.1:{}", snapshot.port)),
                    )
                    .child(
                        caption(
                            if listening {
                                s.t("Listening", "正在监听")
                            } else {
                                s.t("Not ready", "尚未就绪")
                            },
                            cx,
                        )
                        .when(listening, |v| v.text_color(cx.theme().success)),
                    ),
            );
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
                running
                    && snapshot.ready == Some(true)
                    && snapshot.port != s.settings.http_port.unwrap_or(8080),
                "Using the running HTTP port. Saved changes apply on restart.",
                "当前使用运行中的 HTTP 端口，已保存的端口重启后生效。",
            ),
            (
                !running || snapshot.ready == Some(false),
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
                "PAC, SOCKS, or automatic proxy discovery is enabled. Resolve the conflict first.",
                "PAC、SOCKS 或自动代理发现已启用，请先解决冲突。",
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
            "HTTPS uses CONNECT on the HTTP port. Stopping restores system settings.",
            "共用 HTTP 端口，HTTPS 走 CONNECT。停止时恢复原设置。",
        );
        content
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("system-enable")
                            .small()
                            .label(s.t("Enable…", "启用…"))
                            .disabled(busy || enable.is_none())
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if let Some(request) = enable.clone() {
                                    Self::run(s, request, w, cx)
                                }
                            })),
                    )
                    .child(
                        Button::new("system-restore")
                            .ghost()
                            .small()
                            .label(s.t("Restore settings", "恢复原设置"))
                            .disabled(busy || (snapshot.managed.is_none() && !snapshot.stale))
                            .on_click(
                                cx.listener(|s, _, w, cx| Self::run(s, Request::Restore, w, cx)),
                            ),
                    ),
            )
            .child(hint(help, cx))
    }
}

impl Workspace {
    pub(crate) fn listener_changed(&mut self, w: &mut Window, cx: &mut Cx) {
        self.pages.settings.system.invalidate_listener();
        if self.status == "Idle" {
            self.pages.settings.system.unreachable = None;
            self.resolve(Fault::Probe, w, cx);
        }
        self.refresh_system(true, w, cx);
    }

    pub(crate) fn refresh_system(&mut self, force: bool, w: &mut Window, cx: &mut Cx) {
        #[cfg(test)]
        {
            self.system_refresh_entry_hits += 1;
        }
        let panel = &self.pages.settings.system;
        #[cfg(test)]
        if panel.fake.is_none() {
            return;
        }
        if !cfg!(target_os = "macos") || self.transitioning() {
            return;
        }
        if !force
            && (!w.is_window_active()
                || panel.pending.is_some()
                || panel.confirming
                || panel.error.is_some()
                || panel
                    .last_read
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(12)))
        {
            return;
        }
        System::refresh(self, w, cx);
    }

    pub(crate) fn system_failure(&mut self, w: &mut Window, cx: &mut Cx) {
        let panel = &mut self.pages.settings.system;
        panel.restore_failed = true;
        System::refresh(self, w, cx);
    }

    pub(crate) fn stop_blocked(&self) -> bool {
        self.status == "Running"
            && self.pages.settings.system.restore_failed
            && self
                .running
                .is_some_and(|r| r.mode == qianlier::settings::NetworkMode::Proxy)
    }

    pub(crate) fn system_writing(&self) -> bool {
        let panel = &self.pages.settings.system;
        panel.writing() || panel.confirming
    }

    pub(crate) fn system_button(&self, w: &mut Window, cx: &mut Cx) -> impl IntoElement + use<> {
        // A monitor connected to a network bus distinguishes the OS setting
        // from both the local listener and the footer's service selector.
        const MONITOR: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="2" y="2" width="20" height="12" rx="2"/><path d="M12 14v4M5 18h14M5 18v3M19 18v3M12 18v3"/><path stroke-width="3" d="M4 21h2M11 21h2M18 21h2"/></svg>"#;
        let panel = &self.pages.settings.system;
        let snapshot = panel.snapshot.as_ref();
        let busy = panel.pending.is_some()
            || panel.confirming
            || self.proxy_pending.is_some()
            || self.transitioning();
        let port = self.running.and_then(|r| r.ports).map(|p| p.0);
        let managed = snapshot.and_then(|v| v.managed.as_ref());
        let service = snapshot.and_then(|v| v.selected.clone());
        let on = managed.is_some()
            && snapshot.is_some_and(|v| v.ready == Some(true) && Some(v.port) == port);
        let action = snapshot.and_then(|v| {
            if managed.is_some() || v.stale {
                return on.then_some(Request::Restore);
            }
            let service = service.as_ref()?;
            let port = port?;
            v.allows(service, port)
                .then(|| Request::Enable(service.clone(), port))
        });
        let supported = cfg!(target_os = "macos");
        let disabled = !supported || busy || action.is_none();
        let conflict =
            snapshot.is_some_and(|v| v.stale || v.conflict || v.competing || v.managed_mismatch);
        let title = self.t("System proxy", "系统代理");
        let state = if !supported {
            self.t("Available on macOS", "仅适用于 macOS")
        } else if panel.confirming {
            self.t("Awaiting confirmation", "等待确认")
        } else if panel.writing() {
            self.t("Applying network settings…", "正在应用网络设置…")
        } else if busy {
            self.t("Checking status…", "正在检查状态…")
        } else if on && panel.restore_failed {
            self.t(
                "On · Restore failed, retry restoration",
                "已接管 · 恢复失败，重试恢复",
            )
        } else if on && conflict {
            self.t(
                "On · Network conflict, restore settings",
                "已接管 · 网络设置冲突，恢复原设置",
            )
        } else if on {
            self.t("On · Restore original settings", "已接管 · 恢复原设置")
        } else if conflict {
            self.t(
                "Network conflict · Check system proxy diagnostics",
                "网络设置冲突 · 请检查系统代理诊断",
            )
        } else if managed.is_some() {
            self.t(
                "Managed listener unavailable · Check diagnostics",
                "接管端口不可用 · 请检查诊断",
            )
        } else if snapshot.is_none() {
            self.t(
                "Status unknown · Refresh diagnostics",
                "状态未知 · 请刷新诊断",
            )
        } else if port.is_none() {
            self.t(
                "Off · Start the HTTP proxy first",
                "未接管 · 请先启动 HTTP 代理",
            )
        } else if service.is_none() {
            self.t(
                "Off · Choose a network service in the footer",
                "未接管 · 请在底栏选择网络服务",
            )
        } else if action.is_none() {
            self.t(
                "Off · Check the listener in diagnostics",
                "未接管 · 请检查监听状态",
            )
        } else {
            self.t(
                "Off · Enable HTTP and HTTPS proxy…",
                "未接管 · 接管 HTTP 和 HTTPS…",
            )
        };
        let hint = format!("{title} · {state}");
        let focus = &self.menu_focus.system_proxy;
        let warning = conflict || panel.restore_failed || (managed.is_some() && !on);
        let badge = if busy {
            Some(ui::Glyph::Clock)
        } else if warning {
            Some(ui::Glyph::CircleAlert)
        } else if on {
            Some(ui::Glyph::Check)
        } else {
            None
        };
        let color = if on {
            cx.theme().primary
        } else if disabled && badge.is_none() {
            cx.theme().muted_foreground.opacity(0.48)
        } else {
            cx.theme().muted_foreground
        };
        let mark = h_flex()
            .relative()
            .size_6()
            .justify_center()
            .text_color(color)
            .child(Icon::default().data(MONITOR).size_4())
            .when_some(badge, |d, glyph| {
                d.child(
                    h_flex()
                        .absolute()
                        .bottom_0()
                        .right_0()
                        .size_3()
                        .rounded_full()
                        .bg(cx.theme().sidebar)
                        .when(!busy && warning, |d| d.text_color(cx.theme().warning))
                        .child(ui::icon(glyph).size_3()),
                )
            });
        let button = Button::new("system-proxy")
            .ghost()
            .child(mark)
            .accessibility_label(hint.clone())
            .toggled(on)
            .on_click(cx.listener(move |s, _, w, cx| match action.clone() {
                Some(enable @ Request::Enable(..)) => System::confirm_enable(s, enable, w, cx),
                Some(Request::Restore) => System::run(s, Request::Restore, w, cx),
                _ => {}
            }));
        ui::hinted_action("system-proxy-hint", button, focus, disabled, hint, w, cx)
    }
    pub(crate) fn system_confirming(&self) -> bool {
        self.pages.settings.system.confirming
    }
    pub(crate) fn close_service_menu(&mut self) {
        self.pages.settings.system.menu_open = false;
    }
    fn show_services(&mut self, open: bool, cx: &mut Cx) {
        if open {
            self.dismiss_pickers();
        }
        let p = &mut self.pages.settings.system;
        p.menu_open = open;
        p.cursor = p
            .snapshot
            .as_ref()
            .and_then(|v| {
                v.services
                    .iter()
                    .position(|s| Some(s) == v.selected.as_ref())
            })
            .unwrap_or_default();
        p.scroll.scroll_to_item(p.cursor);
        cx.notify();
    }
    fn choose_service(&mut self, name: &str, w: &mut Window, cx: &mut Cx) {
        let panel = &mut self.pages.settings.system;
        let Some(v) = &panel.snapshot else {
            return;
        };
        if panel.pending.is_some()
            || panel.confirming
            || self.proxy_pending.is_some()
            || matches!(self.status.as_str(), "Starting" | "Stopping")
            || v.stale
            || v.managed.is_some()
            || v.selected.as_deref() == Some(name)
            || !v.services.iter().any(|s| s == name)
        {
            return;
        }
        panel.selection = Some(name.to_owned());
        panel.menu_open = false;
        w.focus(&self.menu_focus.service, cx);
        System::refresh(self, w, cx);
    }

    pub(crate) fn service_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let p = &mut self.pages.settings.system;
        if !p.menu_open {
            if self.menu_focus.service.is_focused(w) && matches!(key, "up" | "enter") {
                self.show_services(true, cx);
                return true;
            }
            return false;
        }
        let items = p
            .snapshot
            .as_ref()
            .map(|v| v.services.as_slice())
            .unwrap_or_default();
        let last = items.len().saturating_sub(1);
        match key {
            "escape" => {
                p.menu_open = false;
                w.focus(&self.menu_focus.service, cx);
            }
            "enter"
                if self.menu_focus.service_list.is_focused(w)
                    || self.menu_focus.service.is_focused(w) =>
            {
                if let Some(name) = items.get(p.cursor).cloned() {
                    self.choose_service(&name, w, cx);
                }
            }
            "up" | "down" | "home" | "end" => {
                p.cursor = match key {
                    "up" => p.cursor.saturating_sub(1),
                    "down" => (p.cursor + 1).min(last),
                    "home" => 0,
                    _ => last,
                };
                p.scroll.scroll_to_item(p.cursor);
                w.focus(&self.menu_focus.service_list, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(crate) fn service_picker(&self, w: &Window, cx: &Cx) -> impl IntoElement + use<> {
        use gpui_kit::component::popover::Popover;
        let p = &self.pages.settings.system;
        let v = p.snapshot.as_ref();
        let items = v.map(|v| v.services.as_slice()).unwrap_or_default();
        let name = v.and_then(|v| v.managed.as_deref().or(v.selected.as_deref()));
        let locked = v.is_some_and(|v| v.stale || v.managed.is_some());
        let busy = p.pending.is_some()
            || p.confirming
            || self.transitioning()
            || self.proxy_pending.is_some();
        let state = if locked {
            self.t("Restore before switching", "恢复后可切换服务")
        } else if busy {
            self.t("Working…", "处理中…")
        } else if items.is_empty() {
            self.t("No enabled services", "无可用网络服务")
        } else {
            self.t("Choose network service", "选择网络服务")
        };
        let label = match name {
            Some(name) => format!("{state} · {name}"),
            None => state.to_owned(),
        };
        let trigger = ui::icon_button(
            "system-service",
            if locked {
                ui::Glyph::Lock
            } else {
                service_icon(name.unwrap_or_default())
            },
            label.clone(),
        )
        .track_focus(&self.menu_focus.service)
        .h_6()
        .selected(p.menu_open);
        let picker = Popover::new("services")
            .anchor(Anchor::BottomRight)
            .trigger(trigger)
            .track_focus(&self.menu_focus.service_list)
            .open(p.menu_open)
            .on_open_change(cx.listener(|s, open, _, cx| s.show_services(*open, cx)));
        let mut menu = v_flex().w_64().text_xs().gap_1();
        if locked || items.is_empty() {
            menu = menu.child(
                div()
                    .px_2()
                    .text_color(cx.theme().muted_foreground)
                    .child(state),
            );
        }
        let mut rows = v_flex()
            .id("service-rows")
            .overflow_y_scroll()
            .track_scroll(&p.scroll)
            .max_h(
                (w.viewport_size().height - w.rem_size() * 12.)
                    .max(w.rem_size() * 3.)
                    .min(w.rem_size() * 16.),
            );
        for (ix, service) in items.iter().enumerate() {
            let checked = name == Some(service.as_str());
            let key = service.clone();
            rows = rows.child(
                Button::new(format!("network-{service}"))
                    .ghost()
                    .h_8()
                    .px_2()
                    .w_full()
                    .flex_shrink_0()
                    .accessibility_label(service.clone())
                    .tooltip(service.clone())
                    .toggled(checked)
                    .when(checked, |b| {
                        b.bg(cx.theme().secondary).text_color(cx.theme().foreground)
                    })
                    .when(p.cursor == ix, |b| {
                        b.border_1().border_color(cx.theme().ring)
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .min_w_0()
                            .w_full()
                            .child(ui::icon(service_icon(service)))
                            .child(div().min_w_0().flex_1().truncate().child(service.clone()))
                            .when(checked, |r| r.child(ui::icon(ui::Glyph::Check))),
                    )
                    .disabled(locked || busy || checked)
                    .on_click(cx.listener(move |s, _, w, cx| s.choose_service(&key, w, cx))),
            );
        }
        let control = picker.child(
            menu.child(rows).child(
                h_flex()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_1()
                    .justify_between()
                    .child(
                        button(
                            "service-diagnostics",
                            self.t("Diagnostics…", "系统代理诊断…"),
                        )
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.close_service_menu();
                            s.open_system_proxy(w, cx);
                        })),
                    )
                    .child(
                        ui::icon_button(
                            "service-refresh",
                            ui::Glyph::RefreshCw,
                            self.t("Refresh services", "刷新服务"),
                        )
                        .size_6()
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, w, cx| System::refresh(s, w, cx))),
                    ),
            ),
        );
        div().relative().flex_shrink_0().child(control).when(
            !p.menu_open && self.menu_focus.service.is_focused(w) && w.last_input_was_keyboard(),
            |v| {
                v.child(deferred(
                    div()
                        .absolute()
                        .right_0()
                        .bottom_7()
                        .max_w_80()
                        .truncate()
                        .px_2()
                        .py_1()
                        .text_xs()
                        .rounded(cx.theme().radius)
                        .shadow_md()
                        .bg(cx.theme().popover)
                        .text_color(cx.theme().popover_foreground)
                        .child(label),
                ))
            },
        )
    }

    fn observe_network(&mut self, w: &mut Window, cx: &mut Cx) {
        let panel = &self.pages.settings.system;
        let Some(v) = panel.snapshot.as_ref() else {
            return;
        };
        let probe = panel.unreachable;
        let message = if v.stale {
            Some((
                "Recovery snapshot differs. Restore the original settings.",
                "恢复快照异常，请恢复原设置。",
            ))
        } else if v.conflict || v.competing {
            Some(if v.managed.is_none() {
                (
                    "Proxy conflict. Not managed by Qianlier.",
                    "系统代理冲突，未接管。",
                )
            } else {
                (
                    "Proxy conflict. Check network settings.",
                    "系统代理冲突，请检查网络设置。",
                )
            })
        } else if v.services.is_empty() {
            Some(("No enabled network services", "没有已启用的网络服务"))
        } else if v.managed_mismatch
            || (v.managed.is_some() && v.ready == Some(false) && probe.is_none())
        {
            Some(("Managed proxy endpoint unavailable", "接管端口不可用"))
        } else {
            None
        };
        if let Some((en, zh)) = message {
            self.observe_fault(Issue::localized(Fault::Network, en, zh), w, cx);
        } else {
            self.resolve(Fault::Network, w, cx);
        }
        if let Some(port) = probe {
            self.observe_fault(
                Issue::localized(Fault::Probe, format!("Port {port} unreachable"), format!("端口 {port} 无法连接"))
                    .detail(format!("HTTP · 127.0.0.1:{port}"))
                    .guidance(
                        "Local check failed. Refresh diagnostics. If still unreachable, restart the proxy.",
                        "本机连接检查失败，请刷新诊断。若仍无法连接，请重启代理。",
                    ),
                w,
                cx,
            );
        } else {
            self.resolve(Fault::Probe, w, cx);
        }
    }

    pub(crate) fn system_recovery(&self, actions: Div, fault: Fault, cx: &Cx) -> Div {
        let panel = &self.pages.settings.system;
        let busy = panel.pending.is_some()
            || panel.confirming
            || self.proxy_pending.is_some()
            || self.transitioning();
        let restore = panel
            .snapshot
            .as_ref()
            .is_some_and(|v| v.stale || v.managed.is_some());
        actions
            .child(
                Button::new(("proxy-diagnostics", fault as usize))
                    .small()
                    .ghost()
                    .label(self.t("Diagnostics…", "系统代理诊断…"))
                    .on_click(cx.listener(|s, _, w, cx| s.open_system_proxy(w, cx))),
            )
            .child(
                Button::new(("system-retry", fault as usize))
                    .small()
                    .ghost()
                    .label(self.t("Refresh", "刷新"))
                    .disabled(busy)
                    .on_click(cx.listener(|s, _, w, cx| System::refresh(s, w, cx))),
            )
            .when(restore, |v| {
                v.child(
                    Button::new(("retry-restore", fault as usize))
                        .small()
                        .ghost()
                        .label(self.t("Restore", "恢复"))
                        .disabled(busy)
                        .on_click(
                            cx.listener(|s, _, w, cx| System::run(s, Request::Restore, w, cx)),
                        ),
                )
            })
    }
}

fn service_icon(name: &str) -> ui::Glyph {
    match name.to_ascii_lowercase().as_str() {
        "wi-fi" | "wifi" => ui::Glyph::Wifi,
        "ethernet" | "lan" => ui::Glyph::EthernetPort,
        name if name.ends_with(" lan") || name.ends_with(" ethernet") => ui::Glyph::EthernetPort,
        "usb" => ui::Glyph::Plug,
        name if name.ends_with(" usb") => ui::Glyph::Plug,
        _ => ui::Glyph::Network,
    }
}

#[cfg(test)]
mod tests {
    use super::{Request, Snapshot, System};

    #[test]
    fn listener_warning_requires_a_failed_probe_for_the_running_port() {
        let mut panel = System::default();
        let other_endpoint = Snapshot {
            managed_mismatch: true,
            port: 8080,
            ready: Some(false),
            ..Default::default()
        };
        panel.record_probe(&other_endpoint, Some(8080));
        assert_eq!(panel.unreachable, None);
        for (port, ready, warning) in [
            (0, false, None),
            (8888, false, None),
            (8080, false, Some(8080)),
            (8888, true, Some(8080)),
            (8080, true, None),
        ] {
            let snapshot = Snapshot {
                port,
                ready: Some(ready),
                ..Default::default()
            };
            panel.record_probe(&snapshot, Some(8080));
            assert_eq!(panel.unreachable, warning, "probe {port} ready={ready}");
        }
    }

    #[test]
    fn restart_rejects_a_late_probe_even_on_the_same_port() {
        let mut panel = System {
            snapshot: Some(Snapshot {
                ready: Some(false),
                port: 8080,
                ..Default::default()
            }),
            pending: Some(Request::Read(None)),
            ..Default::default()
        };
        let old = panel.revision;
        panel.invalidate_listener();
        assert!(panel.pending.is_none());
        panel.finish(old, Err("old failure".into()), Some(8080));
        assert!(panel.error.is_none());
        assert_eq!(panel.snapshot.as_ref().unwrap().ready, None);
        panel.finish(
            panel.revision,
            Ok(Snapshot {
                ready: Some(true),
                port: 8080,
                ..Default::default()
            }),
            Some(8080),
        );
        panel.finish(
            old,
            Ok(Snapshot {
                ready: Some(false),
                port: 8080,
                ..Default::default()
            }),
            Some(8080),
        );
        assert_eq!(panel.snapshot.unwrap().ready, Some(true));
        assert_eq!(panel.unreachable, None);
    }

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
            ready: Some(true),
            ..Default::default()
        };
        panel.finish(1, Ok(status.clone()), None);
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
                ready: Some(false),
                ..status.clone()
            },
        ] {
            assert!(!blocked.allows("Ethernet", 8080));
        }
        status.conflict = true;
        panel.finish(2, Ok(status), None);
        panel.finish(1, Err("old failure".into()), None);
        assert!(panel.snapshot.unwrap().conflict && panel.error.is_none());
    }
}
