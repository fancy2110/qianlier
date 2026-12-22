//! Compatibility diagnostics. No VPN capture mode or throughput source exists.
use super::*;
use qianlier::commands::vpn::VpnInterface;

#[derive(Default)]
pub(crate) struct State {
    result: Option<Job<Vec<VpnInterface>>>,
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
                let applied = this.update_in(cx, |s, _, cx| {
                    let state = &mut s.pages.vpn;
                    if s.route != Route::Vpn || state.generation != generation {
                        return false;
                    }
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
        Self::refresh(s, w, cx);
    }
    fn render(&self, s: &Workspace, w: &mut Window, cx: &mut Cx) -> AnyElement {
        let tools = command_bar(w, cx)
            .child(
                button("vpn-back", s.t("Devices", "设备"))
                    .icon(crate::ui::icon(crate::ui::Glyph::ArrowLeft))
                    .on_click(cx.listener(|s, _, w, cx| s.navigate(Route::Devices, w, cx))),
            )
            .child(div().flex_1())
            .child(
                Button::new("vpn-refresh")
                    .ghost()
                    .icon(crate::ui::icon(crate::ui::Glyph::RefreshCw))
                    .small()
                    .disabled(self.refreshing)
                    .label(if self.refreshing {
                        s.t("Checking…", "检查中…")
                    } else {
                        s.t("Refresh", "刷新")
                    })
                    .on_click(cx.listener(|s, _, w, cx| Self::refresh(s, w, cx))),
            );
        let mut body = v_flex().p_3().gap_2().max_w(rems(52.)).child(caption(
            s.t(
                "Readonly · Every 3 s · No VPN controls or capture",
                "每 3 秒刷新 · 只读，不支持启停或抓包",
            ),
            cx,
        ));
        match &self.result {
            None => {}
            Some(Err(error)) => {
                body = body.child(div().text_color(cx.theme().danger).child(format!(
                    "{} {error}",
                    s.t(
                        "Scan failed. Check access and retry.",
                        "扫描失败，请检查权限后重试。"
                    )
                )))
            }
            Some(Ok(rows)) if rows.is_empty() => {
                body = body.child(
                    gpui_kit::component::empty::Empty::new()
                        .p_3()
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
                    .label_width(rems(10.));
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
