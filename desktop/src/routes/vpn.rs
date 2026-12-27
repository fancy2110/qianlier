//! Compatibility diagnostics. No VPN capture mode or throughput source exists.
use super::*;
use qianlier::commands::vpn::VpnInterface;

#[derive(Default)]
pub(crate) struct State {
    result: Option<Job<Vec<VpnInterface>>>,
    back: Option<FocusHandle>,
    polling: Option<Task<()>>,
    navigation: Option<Subscription>,
    generation: u64,
    refreshing: bool,
    #[cfg(test)]
    sample: Option<Job<Vec<VpnInterface>>>,
}

struct Scan(tokio::task::AbortHandle);
impl Drop for Scan {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl State {
    fn stop(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.polling = None;
        self.result = None;
        self.refreshing = false;
    }

    fn refresh(s: &mut Workspace, w: &Window, cx: &mut Cx) {
        let state = &mut s.pages.vpn;
        state.generation = state.generation.wrapping_add(1);
        let generation = state.generation;
        state.refreshing = true;
        let runtime = s.runtime.clone();
        #[cfg(not(test))]
        let backend = s.backend.clone();
        #[cfg(test)]
        let sample = state.sample.clone().unwrap_or_else(|| Ok(Vec::new()));
        state.polling = Some(cx.spawn_in(w, async move |this, cx| {
            loop {
                #[cfg(not(test))]
                let scan = {
                    let backend = backend.clone();
                    runtime.spawn(async move {
                        commands::vpn::get_vpn_status(&backend.state)
                            .await
                            .map(|status| status.interfaces)
                    })
                };
                #[cfg(test)]
                let scan = {
                    let sample = sample.clone();
                    runtime.spawn(async move { sample })
                };
                let _cancel = Scan(scan.abort_handle());
                let result = scan.await.unwrap_or_else(|_| Err("VPN".into()));
                let applied = this.update_in(cx, |s, w, cx| {
                    let state = &mut s.pages.vpn;
                    if s.route != Route::Vpn || state.generation != generation {
                        return false;
                    }
                    if let Err(error) = &result {
                        s.observe_fault(
                            Issue::localized(
                                Fault::Vpn,
                                "VPN scan failed. Check access and retry.",
                                "VPN 扫描失败，请检查权限后重试。",
                            )
                            .detail(safe_reason(error)),
                            w,
                            cx,
                        );
                    } else {
                        s.resolve(Fault::Vpn, w, cx);
                    }
                    let state = &mut s.pages.vpn;
                    state.result = Some(result);
                    state.refreshing = false;
                    cx.notify();
                    true
                });
                if !matches!(applied, Ok(true)) {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(3)).await;
            }
        }));
        cx.notify();
    }
}
impl Panel for State {
    fn enter(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        if s.pages.vpn.navigation.is_none() {
            s.pages.vpn.navigation = Some(cx.subscribe_self(|s, event: &WorkspaceEvent, _| {
                if matches!(event,WorkspaceEvent::Navigated(route) if *route!=Route::Vpn) {
                    s.pages.vpn.stop();
                }
            }));
        }
        let back = cx.focus_handle().tab_stop(true);
        w.focus(&back, cx);
        s.pages.vpn.back = Some(back);
        Self::refresh(s, w, cx);
    }
    fn render(&self, s: &Workspace, w: &mut Window, cx: &mut Cx) -> AnyElement {
        let narrow = w.viewport_size().width < w.rem_size() * 45.;
        let note = s.t(
            "Read-only · Every 3 s · No VPN controls or capture",
            "每 3 秒刷新 · 只读，不支持启停或抓包",
        );
        let tools = command_bar(w, cx)
            .child(
                crate::ui::icon_button(
                    "vpn-back",
                    crate::ui::Glyph::ArrowLeft,
                    s.t("Back to devices", "返回设备"),
                )
                .when_some(self.back.as_ref(), |b, f| b.track_focus(f))
                .on_click(cx.listener(|s, _, w, cx| devices::State::return_from_vpn(s, w, cx))),
            )
            .when(!narrow, |row| row.child(caption(note, cx)))
            .child(div().flex_1())
            .child(
                crate::ui::icon_button(
                    "vpn-refresh",
                    crate::ui::Glyph::RefreshCw,
                    if self.refreshing {
                        s.t("Checking…", "检查中…")
                    } else {
                        s.t("Refresh diagnostics", "刷新诊断")
                    },
                )
                .loading(self.refreshing)
                .disabled(self.refreshing)
                .on_click(cx.listener(|s, _, w, cx| Self::refresh(s, w, cx))),
            );
        let mut body = v_flex()
            .w_full()
            .px_6()
            .py_4()
            .gap_2()
            .max_w(rems(46.))
            .when(narrow, |v| v.child(caption(note, cx)));
        match &self.result {
            None => {
                body = body.child(caption(
                    s.t("Checking VPN interfaces…", "正在检查 VPN 接口…"),
                    cx,
                ))
            }
            Some(Err(_)) => {}
            Some(Ok(rows)) if rows.is_empty() => {
                body = body.child(
                    gpui_kit::component::empty::Empty::new()
                        .px_6()
                        .py_4()
                        .gap_1()
                        .child(s.t(
                            "No connected VPN services or addressed tunnels.",
                            "未发现已连接的 VPN 服务或已分配地址的隧道接口。",
                        ))
                        .child(caption(
                            s.t("Connect a VPN, then refresh.", "连接 VPN 后刷新。"),
                            cx,
                        )),
                )
            }
            Some(Ok(rows)) => {
                let mut list = gpui_kit::component::description_list::DescriptionList::horizontal()
                    .small()
                    .bordered(false)
                    .columns(1)
                    .label_width(if narrow { rems(8.) } else { rems(12.) });
                for row in rows {
                    let service = row.protocol == "System VPN";
                    let kind = if service {
                        s.t("VPN service", "VPN 服务")
                    } else {
                        s.t("Tunnel interface", "隧道接口")
                    };
                    let state = if service {
                        s.t("Connected", "已连接")
                    } else {
                        s.t("Detected", "已检测到")
                    };
                    list = list.item(
                        kind,
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .when(!service, |v| {
                                        v.font_family(cx.theme().mono_font_family.clone())
                                    })
                                    .child(row.name.clone()),
                            )
                            .child(
                                caption(state, cx)
                                    .when(service, |v| v.text_color(cx.theme().success)),
                            )
                            .into_any_element(),
                        1,
                    );
                }
                body = body.child(section(cx).child(list));
            }
        }
        v_flex()
            .size_full()
            .min_h_0()
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape" && !w.has_active_dialog(cx) {
                    devices::State::return_from_vpn(s, w, cx);
                    cx.stop_propagation();
                }
            }))
            .child(tools)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .id("vpn-scroll")
                    .child(body),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests;
