use super::*;
use crate::ui::{Glyph, icon, icon_button, unit};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{empty::Empty, label::Label};

fn group_bytes(n: u64) -> String {
    let digits = n.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    grouped
}

pub(super) fn activity_label(
    connected: bool,
    session_count: usize,
    active_streams: u64,
    chinese: bool,
) -> String {
    if !connected {
        "—".into()
    } else if chinese {
        format!("当前会话 {session_count} · 活动流 {active_streams}")
    } else {
        let sessions = if session_count == 1 {
            "session"
        } else {
            "sessions"
        };
        let streams = if active_streams == 1 {
            "stream"
        } else {
            "streams"
        };
        format!("{session_count} current {sessions} · {active_streams} active {streams}")
    }
}

fn vertical_reveal_delta(
    top: Pixels,
    bottom: Pixels,
    viewport_top: Pixels,
    viewport_bottom: Pixels,
) -> Pixels {
    if top < viewport_top {
        viewport_top - top
    } else if bottom > viewport_bottom {
        viewport_bottom - bottom
    } else {
        px(0.)
    }
}

fn clamped_vertical_offset(offset: Pixels, delta: Pixels, max_offset: Pixels) -> Pixels {
    let next = offset + delta;
    if next > px(0.) {
        px(0.)
    } else if next < -max_offset {
        -max_offset
    } else {
        next
    }
}

fn reveal_request_is_current(pending_id: &str, row_id: &str, is_focused: bool) -> bool {
    pending_id == row_id && is_focused
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct RevealAttempt {
    row: Bounds<Pixels>,
    viewport: Bounds<Pixels>,
    offset: Point<Pixels>,
    max_offset: Pixels,
}

fn observe_row_focus(
    focused_row: &mut Option<String>,
    user_scrolled_focus: &mut Option<String>,
    pending: &mut Option<String>,
    last_attempt: &mut Option<RevealAttempt>,
    device_id: &str,
    is_focused: bool,
) {
    if is_focused {
        if focused_row.as_deref() != Some(device_id) {
            *focused_row = Some(device_id.to_string());
            if user_scrolled_focus.take().as_deref() != Some(device_id) {
                *pending = Some(device_id.to_string());
                last_attempt.take();
            }
        }
    } else if focused_row.as_deref() == Some(device_id) {
        focused_row.take();
        if user_scrolled_focus.as_deref() == Some(device_id) {
            user_scrolled_focus.take();
        }
        cancel_reveal(pending, Some(device_id));
        last_attempt.take();
    }
}

pub(super) fn cancel_reveal(pending: &mut Option<String>, device_id: Option<&str>) {
    if device_id.is_none() || pending.as_deref() == device_id {
        pending.take();
    }
}

fn title(text: &'static str) -> Div {
    div()
        .text_size(unit(14.))
        .line_height(unit(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

fn hint(text: impl Into<SharedString>, cx: &App) -> Div {
    caption(text, cx).text_xs().line_height(unit(18.))
}

fn mode_title(id: &'static str, text: &'static str) -> Label {
    Label::new(text)
        .id(id)
        .text_size(unit(14.))
        .line_height(unit(20.))
        .font_weight(FontWeight::SEMIBOLD)
}

fn field(
    cx: &App,
    id: &'static str,
    label: &'static str,
    value: &Entity<InputState>,
    busy: bool,
) -> Div {
    v_flex()
        .min_w_0()
        .gap_1()
        .child(
            div()
                .text_size(unit(13.))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
        .child(
            crate::ui::field(value, 31., cx)
                .id(id)
                .aria_label(label)
                .h_8()
                .disabled(busy),
        )
}

fn status(key: impl Into<ElementId>, label: &'static str, active: bool, cx: &App) -> Div {
    let color = if active {
        cx.theme().success
    } else {
        cx.theme().muted_foreground
    };
    h_flex()
        .gap_2()
        .text_color(color)
        .child(
            div()
                .size_2()
                .rounded_full()
                .border_1()
                .border_color(color)
                .when(active, |v| v.bg(color)),
        )
        .child({
            let status = div()
                .id(key)
                .role(Role::Status)
                .aria_label(label)
                .child(label);
            #[cfg(test)]
            let status = gpui_kit::test::TestSupportExt::test_support(status);
            status
        })
}

fn qr_image(
    image: Arc<RenderImage>,
    label: &'static str,
    target: f32,
    w: &Window,
) -> impl IntoElement + use<> {
    let side = qr::display_size(&image, target, w);
    let view = div()
        .id(label)
        .role(Role::Image)
        .aria_label(label)
        .flex_shrink_0()
        .size(side)
        .rounded(unit(8.))
        .overflow_hidden()
        .child(img(image).size(side));
    #[cfg(test)]
    let view = gpui_kit::test::TestSupportExt::test_support(view);
    view
}

impl State {
    pub(super) fn page(&self, s: &Workspace, w: &mut Window, cx: &mut Cx) -> AnyElement {
        let narrow = w.viewport_size().width < w.rem_size() * 45.;
        let compact = w.viewport_size().height < w.rem_size() * 25.;
        let gap = if compact { unit(8.) } else { unit(16.) };
        let viewing = self.pair.as_ref().is_some_and(|pair| pair.show_certificate);
        let mut body = v_flex().w_full().gap(gap).py(gap).pb_6();
        if self.refresh_failed {
            body = body.child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .id("devices-stale")
                            .role(Role::Status)
                            .text_color(cx.theme().danger)
                            .child(s.t("Showing last known devices.", "显示上次读取的设备。")),
                    )
                    .child(
                        Button::new("devices-retry")
                            .label(s.t("Retry", "重试"))
                            .disabled(self.read.is_some())
                            .on_click(cx.listener(|s, _, w, cx| Self::refresh(s, w, cx))),
                    ),
            );
        }
        if let (Some(snapshot), Some(bind)) = (&self.snapshot, &self.bind) {
            if snapshot.status.unsaved_devices {
                let warning = s.t(
                    "Access may return after restart. Retry saving before quitting.",
                    "重启后可能恢复授权，请在退出前重试保存。",
                );
                let retry = Button::new("devices-retry-save")
                    .label(s.t("Retry save", "重试保存"))
                    .disabled(self.busy.is_some() || self.refresh_failed)
                    .on_click(
                        cx.listener(|s, _, w, cx| Self::perform(s, w, cx, Action::RetrySave)),
                    );
                body = body.child(
                    h_flex()
                        .bg(crate::ui::palette(cx).danger_surface)
                        .rounded_md()
                        .p_2()
                        .gap_2()
                        .child(
                            div()
                                .id("devices-unsaved")
                                .role(Role::Status)
                                .flex_1()
                                .min_w_0()
                                .text_color(cx.theme().danger)
                                .child(warning),
                        )
                        .child(retry)
                        .on_prepaint(Workspace::protect_toolbar),
                );
            }
            if !self.refresh_failed {
                if !snapshot.listening() {
                    body = body.child(
                        self.gateway(s, bind, snapshot, narrow, cx)
                            .on_prepaint(Workspace::protect_toolbar),
                    );
                } else if viewing
                    && let Some(pair) = &self.pair
                    && self.busy != Some(Operation::Stop)
                {
                    let seconds = pair
                        .lease
                        .deadline
                        .saturating_duration_since(Instant::now())
                        .as_secs_f64()
                        .ceil() as u64;
                    if seconds > 0 {
                        let time = format!("{}:{:02}", seconds / 60, seconds % 60);
                        body = body.child(self.certificate(s, snapshot, Some((pair, time)), w, cx));
                    }
                }
            }
            if let Some(error) = &self.error
                && !(self.save_failed && snapshot.status.unsaved_devices)
            {
                body = body.child(
                    div()
                        .id("device-error")
                        .role(Role::Status)
                        .text_color(cx.theme().danger)
                        .child(error.clone()),
                );
            }
            let pairing_active = self.pair.is_some() && !viewing;
            if pairing_active && !self.refresh_failed {
                body = body.child(self.certificate(s, snapshot, None, w, cx));
            }
            if !viewing {
                body = body.child(self.modes(s, snapshot, bind, narrow, w, cx));
            }
            if !pairing_active && !viewing && !self.refresh_failed {
                body = body.child(self.certificate(s, snapshot, None, w, cx));
            }
        }
        v_flex()
            .size_full()
            .min_h_0()
            .text_size(unit(13.))
            .line_height(unit(19.))
            .child(
                v_flex()
                    .size_full()
                    .min_h_0()
                    .px_6()
                    .capture_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                        if event.keystroke.key != "escape" || w.has_active_dialog(cx) {
                            return;
                        }
                        let state = &mut s.pages.devices;
                        if state.pair.as_ref().is_some_and(|p| p.show_certificate) {
                            state.toggle_certificate(w, cx);
                        } else if state.pair.is_some() || state.expired {
                            Self::dismiss(s, w, cx);
                        } else {
                            return;
                        }
                        cx.stop_propagation();
                    }))
                    .child(
                        self.tools(s, narrow, compact, cx)
                            .on_prepaint(Workspace::protect_toolbar),
                    )
                    .child(
                        div()
                            .id(if self.pair.is_some() {
                                "pairing-scroll"
                            } else {
                                "devices-scroll"
                            })
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .on_scroll({
                                let pending = self.pending_reveal.clone();
                                let focused = self.focused_row.clone();
                                let user_scrolled = self.user_scrolled_focus.clone();
                                let last_attempt = self.last_reveal_attempt.clone();
                                move |_, _, _| {
                                    *user_scrolled.borrow_mut() = focused.borrow().clone();
                                    cancel_reveal(&mut pending.borrow_mut(), None);
                                    last_attempt.borrow_mut().take();
                                }
                            })
                            .on_mouse_down(gpui_kit::MouseButton::Left, {
                                let pending = self.pending_reveal.clone();
                                let focused = self.focused_row.clone();
                                let user_scrolled = self.user_scrolled_focus.clone();
                                let last_attempt = self.last_reveal_attempt.clone();
                                move |_, _, _| {
                                    *user_scrolled.borrow_mut() = focused.borrow().clone();
                                    cancel_reveal(&mut pending.borrow_mut(), None);
                                    last_attempt.borrow_mut().take();
                                }
                            })
                            .child(body)
                            .vertical_scrollbar(&self.scroll),
                    ),
            )
            .into_any_element()
    }

    fn tools(&self, s: &Workspace, narrow: bool, compact: bool, cx: &mut Cx) -> Div {
        let snapshot = self.snapshot.as_ref().filter(|_| !self.refresh_failed);
        let label = match (self.busy, snapshot.map(|v| v.status.state.as_str())) {
            (Some(Operation::Start), _) | (_, Some("starting")) => s.t("Starting…", "正在启动…"),
            (Some(Operation::Stop), _) | (_, Some("stopping")) => s.t("Stopping…", "正在停止…"),
            (_, None) if self.refresh_failed => s.t("Last snapshot", "上次快照"),
            (_, None) => s.t("Checking…", "检查中…"),
            (_, Some("failed")) => s.t("Start failed", "启动失败"),
            (Some(Operation::Pair), _) => s.t("Starting pairing…", "正在发起配对…"),
            (_, _) if self.pair.is_some() => s.t("Pairing", "配对中"),
            (_, Some("connected")) => s.t("Connected", "网关已连接"),
            (_, Some("listening" | "pairing")) => s.t("Listening", "监听中"),
            _ => s.t("Stopped", "已停止"),
        };
        let active = snapshot.is_some_and(Snapshot::listening);
        let mut top = h_flex()
            .gap_3()
            .child(status("gateway-state", label, active, cx).font_weight(FontWeight::SEMIBOLD));
        let mut actions = h_flex().gap_1().min_w_0().flex_1();
        if let Some(snapshot) = snapshot.filter(|_| active) {
            let endpoint = format!("{}:{}", snapshot.status.host, snapshot.status.port);
            let mut endpoints = h_flex().items_center().gap_2().flex_wrap().min_w_0().child(
                Label::new(endpoint)
                    .id("gateway-endpoint")
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(unit(12.))
                    .line_height(unit(18.))
                    .text_color(cx.theme().muted_foreground),
            );
            if !snapshot.lan.is_empty() {
                let mut lan = h_flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .min_w_0()
                    .child(hint("LAN", cx));
                for ip in &snapshot.lan {
                    lan = lan.child(
                        Label::new(ip.to_string())
                            .id(format!("gateway-lan-{ip}"))
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(unit(12.))
                            .line_height(unit(18.))
                            .text_color(cx.theme().muted_foreground),
                    );
                }
                endpoints = endpoints.child(lan);
            }
            actions = actions.child(endpoints).child(div().flex_1());
        }
        if !narrow {
            top = top.child(actions);
            actions = h_flex().gap_1();
        }
        top = top
            .child(div().flex_grow(1.))
            .child(
                button("vpn-diagnostics", s.t("VPN diagnostics", "VPN 诊断"))
                    .h_8()
                    .when_some(self.vpn_focus.as_ref(), |b, f| b.track_focus(f))
                    .on_click(cx.listener(|s, _, w, cx| s.navigate(Route::Vpn, w, cx))),
            )
            .child(
                icon_button(
                    "devices-refresh",
                    Glyph::RefreshCw,
                    s.t("Refresh gateway and devices", "刷新网关和设备"),
                )
                .disabled(self.busy.is_some() || self.read.is_some())
                .on_click(cx.listener(|s, _, w, cx| Self::refresh(s, w, cx))),
            );
        if active {
            actions = actions.child(
                button("gateway-stop", s.t("Stop gateway…", "停止网关…"))
                    .when_some(self.bind.as_ref(), |b, bind| b.track_focus(&bind.stop))
                    .h_8()
                    .disabled(self.busy.is_some())
                    .on_click(cx.listener(|s, _, w, cx| {
                        if let Some(bind) = &s.pages.devices.bind {
                            w.focus(&bind.stop, cx);
                        }
                        Self::confirm_stop(s, w, cx)
                    })),
            );
            if self.pair.is_none()
                && !self.expired
                && let Some(bind) = &self.bind
            {
                actions = actions.child(self.pair_start(s, bind, cx));
            }
        }
        let tools = v_flex()
            .flex_shrink_0()
            .py(if compact { unit(3.) } else { unit(6.) })
            .border_b_1()
            .border_color(cx.theme().border);
        if !active {
            tools.child(top)
        } else if narrow {
            tools.child(top).child(actions.w_full().flex_none())
        } else {
            tools.child(
                top.child(div().w_px().h_6().mx_2().bg(cx.theme().border))
                    .child(actions),
            )
        }
    }

    fn pair_start(&self, s: &Workspace, bind: &Bind, cx: &mut Cx) -> Button {
        Button::new("pair-start")
            .primary()
            .h_8()
            .track_focus(&bind.pair_start)
            .disabled(self.busy.is_some())
            .label(if self.expired {
                s.t("Pair again", "重新配对")
            } else {
                s.t("Pair device", "配对设备")
            })
            .on_click(cx.listener(|s, _, w, cx| Self::perform(s, w, cx, Action::Pair)))
    }

    fn gateway(
        &self,
        s: &Workspace,
        bind: &Bind,
        snapshot: &Snapshot,
        narrow: bool,
        cx: &mut Cx,
    ) -> Div {
        let disabled = self.busy.is_some()
            || matches!(snapshot.status.state.as_str(), "starting" | "stopping");
        let hint_text = if bind.host.read(cx).value().trim() == "0.0.0.0" {
            s.t(
                "All interfaces are exposed. Use only on a trusted, isolated network.",
                "将开放所有接口，仅在可信的隔离网络中使用。",
            )
        } else {
            s.t(
                "127.0.0.1 is local only. Use LAN addresses only on trusted test networks.",
                "127.0.0.1 仅限本机连接。仅在可信测试网络中使用局域网地址。",
            )
        };
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .items_end()
                    .flex_wrap()
                    .child(
                        field(
                            cx,
                            "gateway-host",
                            s.t("Bind IPv4", "绑定 IPv4"),
                            &bind.host,
                            disabled,
                        )
                        .flex_1()
                        .min_w_32()
                        .max_w(rems(15.)),
                    )
                    .child(
                        field(
                            cx,
                            "gateway-port",
                            s.t("Port", "端口"),
                            &bind.port,
                            disabled,
                        )
                        .w(unit(if narrow { 84. } else { 128. })),
                    )
                    .child(
                        Button::new("gateway-start")
                            .h_8()
                            .primary()
                            .disabled(disabled)
                            .label(s.t("Start gateway", "启动网关"))
                            .on_click(cx.listener(|s, _, w, cx| Self::start(s, w, cx))),
                    ),
            )
            .child(hint(hint_text, cx))
    }

    fn cancel_button(s: &Workspace, cx: &mut Cx) -> Button {
        Button::new("pair-cancel")
            .h_8()
            .px_2()
            .label(s.t("Cancel", "取消"))
            .disabled(s.pages.devices.busy.is_some())
            .on_click(cx.listener(|s, _, w, cx| Self::dismiss(s, w, cx)))
    }

    fn pairing(&self, s: &Workspace, pair: &Pairing, time: String, w: &Window, cx: &mut Cx) -> Div {
        let tight = w.viewport_size().width < w.rem_size() * 53.;
        let wide = w.viewport_size().width >= w.rem_size() * 66.;
        let disabled = self.busy.is_some();
        let digits = &pair.lease.code;
        let code = format!("{} {}", &digits[..3], &digits[3..]);
        let mut left = v_flex()
            .gap(if wide { unit(12.) } else { unit(8.) })
            .w(unit(if tight {
                108.
            } else if wide {
                400.
            } else {
                292.
            }));
        let mut code_block = v_flex()
            .gap_1()
            .when(tight, |v| v.items_center())
            .when(!tight, |v| v.child(hint(s.t("Pairing code", "配对码"), cx)))
            .child(
                div()
                    .font_family(cx.theme().mono_font_family.clone())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(unit(if tight {
                        18.
                    } else if wide {
                        26.
                    } else {
                        22.
                    }))
                    .child(code),
            )
            .child(hint(
                if tight {
                    time
                } else {
                    format!("{} {time}", s.t("Expires in", "剩余"))
                },
                cx,
            ));
        let mut content = if tight {
            v_flex().items_center().gap_1()
        } else {
            h_flex().gap(if wide { unit(20.) } else { unit(12.) })
        };
        if let Some(image) = &pair.image {
            content = content.child(qr_image(
                image.clone(),
                s.t("Pairing QR code", "设备配对码"),
                if tight {
                    100.
                } else if wide {
                    146.
                } else {
                    132.
                },
                w,
            ));
        } else {
            code_block = code_block.child(hint(s.t("Manual pairing", "手动配对"), cx));
        }
        let guide = if pair.image.is_some() {
            s.t(
                "Scan and compare the two codes.",
                "在手机上扫码，核对两端的六位码。",
            )
        } else {
            s.t(
                "No LAN address. Verify the code manually.",
                "无可用局域网地址，请手动核对六位码。",
            )
        };
        if !tight {
            left = left
                .child(title(s.t("Pair a new device", "配对新设备")))
                .child(hint(guide, cx));
        }
        left = left.child(content.child(code_block));
        let mut form = v_flex().flex_1().min_w_0().gap(if tight {
            unit(4.)
        } else if wide {
            unit(16.)
        } else {
            unit(12.)
        });
        if !tight {
            form = form
                .border_l_1()
                .border_color(cx.theme().border)
                .pl(if wide { unit(32.) } else { unit(20.) })
                .child(title(s.t("Verify and authorize", "核对并授权")));
        }
        form = if let Some(message) = &pair.validation {
            form.child(
                hint(message.clone(), cx)
                    .id("pair-validation")
                    .role(Role::Status)
                    .text_color(cx.theme().danger),
            )
        } else {
            form.child(hint(
                if tight {
                    guide
                } else {
                    s.t(
                        "Enter the details shown on the device.",
                        "按手机显示的信息填写。",
                    )
                },
                cx,
            ))
        };
        let confirm = Button::new("pair-confirm")
            .h_8()
            .px_2()
            .primary()
            .disabled(disabled)
            .label(if self.busy == Some(Operation::Confirm) {
                s.t("Authorizing…", "正在授权…")
            } else {
                s.t("Authorize", "确认授权")
            })
            .on_click(cx.listener(|s, _, w, cx| Self::confirm(s, w, cx)));
        // Keep Tab order from the code to Authorize and then Cancel.
        let actions = h_flex()
            .flex_row_reverse()
            .gap(if tight { unit(4.) } else { unit(8.) })
            .child(confirm)
            .child(Self::cancel_button(s, cx));
        let identity = h_flex()
            .gap(if tight { unit(8.) } else { unit(12.) })
            .child(
                field(
                    cx,
                    "pair-id",
                    s.t("Device ID", "设备 ID"),
                    &pair.id,
                    disabled,
                )
                .flex_1(),
            )
            .child(
                field(
                    cx,
                    "pair-name",
                    s.t("Device name", "设备名称"),
                    &pair.name,
                    disabled,
                )
                .flex_1(),
            );
        let code = field(
            cx,
            "pair-code",
            s.t("Six-digit code", "六位配对码"),
            &pair.code,
            disabled,
        )
        .min_w_24()
        .flex_1()
        .max_w(rems(13.));
        form = form.child(identity).child(
            h_flex()
                .items_end()
                .justify_between()
                .gap_2()
                .flex_wrap()
                .child(code)
                .child(actions),
        );
        let row = if w.viewport_size().width < w.rem_size() * 28. {
            v_flex()
        } else {
            h_flex()
        };
        row.gap(if tight {
            unit(12.)
        } else if wide {
            unit(32.)
        } else {
            unit(20.)
        })
        .items_start()
        .child(left)
        .child(form)
        .capture_action(cx.listener(
            |s, action: &gpui_kit::component::input::Enter, w, cx| {
                if action.secondary {
                    return;
                }
                if let Some(pair) = &s.pages.devices.pair {
                    if pair.code.focus_handle(cx).is_focused(w) {
                        Self::confirm(s, w, cx);
                    } else if pair.id.focus_handle(cx).is_focused(w)
                        || pair.name.focus_handle(cx).is_focused(w)
                    {
                        w.focus_next(cx);
                    } else {
                        return;
                    }
                    cx.stop_propagation();
                }
            },
        ))
    }

    fn empty_hint(&self, s: &Workspace, snapshot: &Snapshot) -> &'static str {
        if self.refresh_failed {
            return s.t(
                "Retry to check the latest authorizations.",
                "请重试以核对最新授权。",
            );
        }
        if self.busy.is_some() {
            return s.t("Waiting for the gateway…", "正在等待网关响应…");
        }
        if self.expired {
            return s.t(
                "Start a new pairing to authorize a device.",
                "重新配对后可授权设备。",
            );
        }
        if let Some(pair) = &self.pair {
            if pair.show_certificate {
                return s.t(
                    "Return to pairing to verify device details.",
                    "返回配对，核对设备信息。",
                );
            }
            if pair.validation.is_some() {
                return s.t(
                    "Correct the details above before authorizing.",
                    "请修正上方信息后再授权。",
                );
            }
            return s.t(
                "Verify the device details and authorize.",
                "核对设备信息并确认授权。",
            );
        }
        if snapshot.listening() {
            s.t(
                "Choose Pair device to authorize one.",
                "选择「配对设备」开始授权。",
            )
        } else {
            s.t(
                "Start the gateway to pair a device.",
                "启动网关后即可配对。",
            )
        }
    }

    fn modes(
        &self,
        s: &Workspace,
        snapshot: &Snapshot,
        bind: &Bind,
        narrow: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Div {
        v_flex()
            .gap_2()
            .child(title(s.t("Connection modes", "连接方式")))
            .child(
                v_flex()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded_md()
                    .overflow_hidden()
                    .child(self.regular_proxy(s, snapshot, cx))
                    .child(self.vpn_proxy(s, snapshot, bind, narrow, w, cx)),
            )
    }

    fn regular_proxy(
        &self,
        s: &Workspace,
        snapshot: &Snapshot,
        cx: &mut Cx,
    ) -> impl IntoElement + use<> {
        let running = snapshot.proxy.is_some();
        let mut header = h_flex()
            .items_center()
            .gap_2()
            .flex_wrap()
            .child(
                icon(Glyph::Globe)
                    .size_4()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(mode_title(
                "regular-proxy-title",
                s.t("Regular proxy", "普通代理"),
            ))
            .child(status(
                "proxy-state",
                if running {
                    s.t("Running", "运行中")
                } else {
                    s.t("Not running", "未运行")
                },
                running,
                cx,
            ));
        if running {
            header = header.child(div().flex_1());
        } else {
            header = header.child(
                Label::new(s.t(
                    "Start the proxy from the title bar to share this address on the LAN.",
                    "请在顶部工具栏启动代理后，通过局域网连接。",
                ))
                .id("proxy-unavailable")
                .text_xs()
                .line_height(unit(18.))
                .text_color(cx.theme().muted_foreground),
            );
        }
        let mut card = v_flex().id("regular-proxy").gap_2().p_3().child(header);
        let Some(proxy) = &snapshot.proxy else {
            return card.child(hint(
                s.t(
                    "Changing this view does not modify system proxy settings.",
                    "此页面不会修改系统代理设置。",
                ),
                cx,
            ));
        };
        if snapshot.lan.is_empty() {
            card = card.child(
                Label::new(s.t(
                    "No LAN address detected. Connect this Mac to a network to share the proxy.",
                    "未检测到局域网地址，请先将本机连接到网络。",
                ))
                .id("proxy-no-lan")
                .text_xs()
                .line_height(unit(18.))
                .text_color(cx.theme().muted_foreground),
            );
        } else {
            let mut rows = v_flex().gap_1();
            for ip in &snapshot.lan {
                let address = format!("{ip}:{}", proxy.http_port);
                let copied = self.proxy_copied.as_deref() == Some(address.as_str());
                let copy_label = if copied {
                    s.t("Copied", "已复制")
                } else {
                    s.t("Copy proxy address", "复制代理地址")
                };
                let target = address.clone();
                rows = rows.child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(hint(s.t("HTTP proxy", "HTTP 代理"), cx).flex_shrink_0())
                        .child(
                            Label::new(address)
                                .id(format!("proxy-address-{ip}"))
                                .selectable(true)
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_size(unit(13.))
                                .line_height(unit(20.))
                                .min_w_0()
                                .flex_1(),
                        )
                        .child(
                            Button::new(SharedString::from(format!("proxy-copy-{ip}")))
                                .ghost()
                                .size_8()
                                .icon(if copied {
                                    icon(Glyph::Check).size_4().text_color(cx.theme().success)
                                } else {
                                    icon(Glyph::Copy).size_4()
                                })
                                .tooltip_show_delay(Duration::from_millis(420))
                                .accessibility_label(copy_label)
                                .tooltip(copy_label)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    Self::copy_proxy_address(s, w, cx, target.clone())
                                })),
                        ),
                );
            }
            card = card.child(rows).child(hint(
                s.t(
                    "Set the device HTTP proxy to this address. For HTTPS inspection, install the public root certificate below.",
                    "在设备上将 HTTP 代理设为上述地址；如需解析 HTTPS，请安装下方公开根证书。",
                ),
                cx,
            ));
        }
        match &snapshot.certificate {
            Certificate::Ready { url: Some(url), .. } => {
                let copy_label = if self.cert_copied {
                    s.t("Copied", "已复制")
                } else {
                    s.t("Copy link", "复制链接")
                };
                card.child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(hint(s.t("Certificate link", "证书链接"), cx).flex_shrink_0())
                        .child(
                            Label::new(url.clone())
                                .id("proxy-cert-url")
                                .selectable(true)
                                .font_family(cx.theme().mono_font_family.clone())
                                .text_size(unit(13.))
                                .line_height(unit(20.))
                                .min_w_0()
                                .flex_1(),
                        )
                        .child(
                            Button::new("proxy-cert-copy")
                                .ghost()
                                .size_8()
                                .icon(if self.cert_copied {
                                    icon(Glyph::Check).size_4().text_color(cx.theme().success)
                                } else {
                                    icon(Glyph::Copy).size_4()
                                })
                                .tooltip_show_delay(Duration::from_millis(420))
                                .accessibility_label(copy_label)
                                .tooltip(copy_label)
                                .on_click(
                                    cx.listener(|s, _, w, cx| Self::copy_certificate(s, w, cx)),
                                ),
                        ),
                )
            }
            _ => card.child(hint(
                s.t(
                    "No certificate link yet. See the public root certificate below.",
                    "暂无证书链接，请查看下方公开根证书。",
                ),
                cx,
            )),
        }
    }

    fn vpn_proxy(
        &self,
        s: &Workspace,
        snapshot: &Snapshot,
        bind: &Bind,
        narrow: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) -> impl IntoElement + use<> {
        let viewing = self.pair.as_ref().is_some_and(|pair| pair.show_certificate);
        let mut card = v_flex()
            .id("vpn-proxy")
            .gap_2()
            .p_3()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        icon(Glyph::Smartphone)
                            .size_4()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(mode_title("vpn-proxy-title", s.t("VPN proxy", "VPN 代理")))
                    .child(hint(
                        s.t(
                            "Pair a mobile client to tunnel traffic through the gateway.",
                            "配合手机客户端扫码配对后建立隧道。",
                        ),
                        cx,
                    )),
            );
        if !self.refresh_failed && !viewing {
            if self.expired && self.busy != Some(Operation::Stop) {
                card = card.child(
                    h_flex()
                        .flex_wrap()
                        .gap_2()
                        .child(div().id("pair-expired").role(Role::Status).child(
                            s.t("Pairing expired. Code invalid.", "配对已过期，旧码已失效。"),
                        ))
                        .child(self.pair_start(s, bind, cx))
                        .child(Self::cancel_button(s, cx)),
                );
            } else if let Some(pair) = &self.pair
                && self.busy != Some(Operation::Stop)
            {
                let seconds = pair
                    .lease
                    .deadline
                    .saturating_duration_since(Instant::now())
                    .as_secs_f64()
                    .ceil() as u64;
                if seconds > 0 {
                    let time = format!("{}:{:02}", seconds / 60, seconds % 60);
                    card = card.child(self.pairing(s, pair, time, w, cx));
                }
            } else if snapshot.endpoint().is_none() && self.busy.is_none() {
                card = card.child(hint(
                    s.t(
                        "To pair a phone, bind to a trusted LAN address.",
                        "连接手机前，请改用可信局域网地址监听。",
                    ),
                    cx,
                ));
            }
        }
        card.child(self.devices(s, snapshot, narrow, w, cx))
    }

    fn devices(
        &self,
        s: &Workspace,
        snapshot: &Snapshot,
        narrow: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Div {
        let rows = &snapshot.status.devices;
        let online = rows.iter().filter(|d| d.connected).count();
        let count = if s.chinese {
            format!("{online} 在线 · 共 {} 台", rows.len())
        } else {
            format!("{online} online · {} total", rows.len())
        };
        let list = v_flex()
            .gap_2()
            .pt_3()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_3()
                    .child(title(s.t("Authorized devices", "已授权设备")))
                    .when(!rows.is_empty(), |v| v.child(hint(count, cx))),
            );
        if rows.is_empty() {
            return list.child(
                Empty::new().p_1().items_start().text_left().child(
                    h_flex()
                        .gap_3()
                        .child(
                            icon(Glyph::Smartphone)
                                .size_5()
                                .text_color(cx.theme().muted_foreground),
                        )
                        .child(
                            v_flex()
                                .gap_1()
                                .child(s.t("No authorized devices", "暂无授权设备"))
                                .child(
                                    Label::new(self.empty_hint(s, snapshot))
                                        .id("vpn-empty-hint")
                                        .text_xs()
                                        .line_height(unit(18.))
                                        .text_color(cx.theme().muted_foreground),
                                ),
                        ),
                ),
            );
        }
        // Header and every device use the same column widths, including the action slot.
        let connection = rems(6.);
        let sessions = rems(9.);
        let traffic_width = rems(11.);
        let action = rems(6.);
        let mut table = v_flex();
        if !narrow {
            table = table.child(
                h_flex()
                    .gap_2()
                    .px_2()
                    .h_8()
                    .bg(cx.theme().muted)
                    .child(hint(s.t("Device / ID", "设备 / ID"), cx).flex_1())
                    .child(hint(s.t("Connection", "连接"), cx).w(connection))
                    .child(hint(s.t("Sessions / streams", "会话 / 流"), cx).w(sessions))
                    .child(
                        hint(s.t("Gateway traffic", "网关流量"), cx)
                            .w(traffic_width)
                            .text_right(),
                    )
                    .child(div().w(action)),
            );
        }
        for d in rows {
            let id = d.device_id.clone();
            let name = d.device_name.clone();
            let at = d.paired_at.clone();
            let id_text = hint(id.clone(), cx).font_family(cx.theme().mono_font_family.clone());
            #[cfg(test)]
            let id_text = gpui_kit::base::TestTextExt::test_text(id_text, id.clone());
            let selected = self.authorized.as_ref().filter(|(key, _)| key == &id);
            let identity = v_flex()
                .id(format!("identity-{id}"))
                .flex_1()
                .min_w_0()
                .gap_1()
                .when_some(selected, |v, (_, focus)| v.track_focus(focus))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(name.clone()))
                .child(id_text)
                .when(selected.is_some() && !d.connected, |v| {
                    v.child(
                        hint(
                            s.t(
                                "Authorized. Waiting for connection.",
                                "已授权，等待设备连接。",
                            ),
                            cx,
                        )
                        .id("new-authorization")
                        .role(Role::Status),
                    )
                });
            #[cfg(test)]
            let identity = gpui_kit::test::TestSupportExt::test_support(identity);
            let connected = status(
                format!("connection-{id}"),
                if d.connected {
                    s.t("Online", "在线")
                } else {
                    s.t("Offline", "离线")
                },
                d.connected,
                cx,
            );
            let visit = self.visit;
            let focus = w
                .use_keyed_state(format!("revoke-focus-{id}"), cx, |_, cx| {
                    cx.focus_handle().tab_stop(true)
                })
                .read(cx)
                .clone();
            let revoke_focus = focus.clone();
            let revoke_id = id.clone();
            let revoke = Button::new(SharedString::from(format!("revoke-{id}")))
                .ghost()
                .small()
                .h_8()
                .track_focus(&focus)
                .label(s.t("Revoke…", "撤销授权…"))
                .accessibility_label(format!(
                    "{} {name} · {id}",
                    s.t("Revoke access for", "撤销授权")
                ))
                .when(!self.refresh_failed, |b| b.text_color(cx.theme().danger))
                .disabled(self.busy.is_some() || self.refresh_failed)
                .on_click(cx.listener(move |s, _, w, cx| {
                    if s.pages.devices.visit == visit {
                        w.focus(&revoke_focus, cx);
                        Self::confirm_revoke(s, &name, revoke_id.clone(), at.clone(), w, cx);
                    }
                }));
            let counts = activity_label(d.connected, d.session_count, d.active_streams, s.chinese);
            let traffic = if d.connected {
                let mut lines = if narrow {
                    h_flex().flex_wrap().gap_3()
                } else {
                    v_flex()
                };
                for (label, n) in [
                    (s.t("RX", "接收"), d.bytes_received),
                    (s.t("TX", "发送"), d.bytes_sent),
                ] {
                    lines = lines.child(
                        h_flex().gap_2().child(hint(label, cx)).child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_right()
                                .text_xs()
                                .font_family(cx.theme().mono_font_family.clone())
                                .child(format!("{} B", group_bytes(n))),
                        ),
                    );
                }
                lines
            } else {
                div().text_right().child("—")
            };
            let row = if narrow {
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(identity)
                            .child(connected)
                            .child(revoke),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(hint(counts, cx).id(format!("device-activity-{id}")))
                            .child(div().flex_1())
                            .child(traffic),
                    )
            } else {
                h_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .min_w_0()
                            .flex_1()
                            .gap_2()
                            .child(
                                icon(Glyph::Smartphone)
                                    .size_4()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(identity),
                    )
                    .child(connected.w(connection))
                    .child(div().w(sessions).child(counts))
                    .child(traffic.w(traffic_width))
                    .child(revoke.w(action))
            };
            let focus_scroll = self.scroll.clone();
            let focus_pending = self.pending_reveal.clone();
            let focus_seen = self.focused_row.clone();
            let user_scrolled = self.user_scrolled_focus.clone();
            let last_attempt = self.last_reveal_attempt.clone();
            let paint_focus = focus.clone();
            let paint_id = id.clone();
            let row = row
                .min_h(unit(58.))
                .p_2()
                .border_t_1()
                .border_color(cx.theme().border)
                .when(selected.is_some(), |v| v.bg(cx.theme().secondary))
                .id(format!("device-row-{id}"))
                .on_prepaint(move |bounds, w, _| {
                    observe_row_focus(
                        &mut focus_seen.borrow_mut(),
                        &mut user_scrolled.borrow_mut(),
                        &mut focus_pending.borrow_mut(),
                        &mut last_attempt.borrow_mut(),
                        &paint_id,
                        paint_focus.is_focused(w),
                    );
                    let Some(pending_id) = focus_pending.borrow().clone() else {
                        return;
                    };
                    if !reveal_request_is_current(&pending_id, &paint_id, paint_focus.is_focused(w))
                    {
                        return;
                    }
                    let viewport = focus_scroll.bounds();
                    let offset = focus_scroll.offset();
                    let max_offset = focus_scroll.max_offset().y;
                    let delta = vertical_reveal_delta(
                        bounds.top(),
                        bounds.bottom(),
                        viewport.top(),
                        viewport.bottom(),
                    );
                    if delta == px(0.) {
                        focus_pending.borrow_mut().take();
                        last_attempt.borrow_mut().take();
                        return;
                    }
                    let attempt = RevealAttempt {
                        row: bounds,
                        viewport,
                        offset,
                        max_offset,
                    };
                    let next = clamped_vertical_offset(offset.y, delta, max_offset);
                    if next == offset.y || last_attempt.borrow().as_ref() == Some(&attempt) {
                        *last_attempt.borrow_mut() = Some(attempt);
                        return;
                    }
                    *last_attempt.borrow_mut() = Some(attempt);
                    focus_scroll.set_offset(point(offset.x, next));
                    w.request_animation_frame();
                });
            #[cfg(test)]
            let row = gpui_kit::test::TestSupportExt::test_support(row);
            table = table.child(row);
        }
        list.child(table.on_prepaint(Workspace::protect_toolbar))
    }

    fn confirm_stop(s: &Workspace, w: &mut Window, cx: &mut Cx) {
        Self::danger_dialog(
            s,
            s.t("Stop gateway?", "停止网关？").into(),
            s.t(
                "All tunnels will close and pending pairings will end. Authorizations will remain.",
                "将断开所有隧道并结束配对，保留已有授权。",
            )
            .into(),
            s.t("Stop gateway", "停止网关"),
            || Action::Stop,
            w,
            cx,
        );
    }

    fn confirm_revoke(
        s: &Workspace,
        name: &str,
        id: String,
        at: String,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let question = if s.chinese {
            format!("撤销「{name}」的授权？")
        } else {
            format!("Revoke access for “{name}”?")
        };
        let detail = format!(
            "ID {id}\n{}",
            s.t(
                "All its tunnels will close. Reconnecting requires pairing again.",
                "该设备的所有隧道都将断开。再次连接需重新配对。"
            )
        );
        Self::danger_dialog(
            s,
            question,
            detail,
            s.t("Revoke", "撤销授权"),
            move || Action::Revoke(id.clone(), at.clone()),
            w,
            cx,
        );
    }

    fn danger_dialog(
        s: &Workspace,
        question: String,
        detail: String,
        ok: &'static str,
        action: impl Fn() -> Action + 'static,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let view = cx.weak_entity();
        let visit = s.pages.devices.visit;
        let cancel = cx.focus_handle().tab_stop(true);
        let initial = std::cell::Cell::new(true);
        let action = std::rc::Rc::new(action);
        let dismiss = s.t("Cancel", "取消");
        w.open_alert_dialog(cx, move |alert, w, cx| {
            if initial.replace(false) {
                w.focus(&cancel, cx);
            }
            let view = view.clone();
            let action = action.clone();
            alert
                .title(question.clone())
                .description(detail.clone())
                .footer(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("cancel")
                                .track_focus(&cancel)
                                .label(dismiss)
                                .on_click(|_, w, cx| w.close_dialog(cx)),
                        )
                        .child(
                            Button::new("ok")
                                .danger()
                                .label(ok)
                                .on_click(move |_, w, cx| {
                                    w.close_dialog(cx);
                                    if let Err(error) = view.update(cx, |s, cx| {
                                        if s.pages.devices.visit == visit {
                                            Self::perform(s, w, cx, action());
                                        }
                                    }) {
                                        eprintln!("Devices window closed: {error}");
                                    }
                                }),
                        ),
                )
        });
    }

    fn certificate(
        &self,
        s: &Workspace,
        snapshot: &Snapshot,
        resume: Option<(&Pairing, String)>,
        w: &Window,
        cx: &mut Cx,
    ) -> Div {
        let local = resume.is_none();
        let narrow = w.viewport_size().width < w.rem_size() * 45.;
        let mut description = v_flex().gap_1().min_w_0().flex_1().child(title(if local {
            s.t("Public root certificate", "公开根证书")
        } else {
            s.t("Download public root certificate", "下载公开根证书")
        }));
        let mut actions = h_flex().gap_2().flex_wrap();
        if let Some((pair, _)) = &resume {
            actions = actions.child(
                crate::ui::icon_button(
                    "cert-back",
                    crate::ui::Glyph::ArrowLeft,
                    s.t("Back to pairing", "返回配对"),
                )
                .track_focus(&pair.switch_focus)
                .on_click(cx.listener(|s, _, w, cx| s.pages.devices.toggle_certificate(w, cx))),
            );
        }
        match &snapshot.certificate {
            Certificate::Missing | Certificate::Unavailable => {
                description = description.child(hint(
                    if matches!(&snapshot.certificate, Certificate::Missing) {
                        s.t(
                            "Set up a CA before installing it on a test device.",
                            "尚无证书，请先配置 CA。",
                        )
                    } else {
                        s.t(
                            "Cannot verify the public certificate.",
                            "无法校验公开证书。",
                        )
                    },
                    cx,
                ));
                actions = actions.child(
                    Button::new("cert-settings")
                        .label(s.t("Certificate settings", "证书设置"))
                        .on_click(cx.listener(|s, _, w, cx| s.open_certificate_settings(w, cx))),
                );
            }
            Certificate::Ready { pem, url } => {
                if let Some(url) = url {
                    let copy_label = if self.cert_copied {
                        s.t("Copied", "已复制")
                    } else {
                        s.t("Copy link", "复制链接")
                    };
                    description = description.child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .min_w_0()
                            .child(
                                Label::new(url.clone())
                                    .id("cert-url")
                                    .selectable(true)
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_size(unit(13.))
                                    .line_height(unit(20.))
                                    .min_w_0()
                                    .flex_1(),
                            )
                            .child(
                                Button::new("cert-copy")
                                    .ghost()
                                    .size_8()
                                    .icon(if self.cert_copied {
                                        icon(Glyph::Check).size_4().text_color(cx.theme().success)
                                    } else {
                                        icon(Glyph::Copy).size_4()
                                    })
                                    .tooltip_show_delay(Duration::from_millis(420))
                                    .accessibility_label(copy_label)
                                    .tooltip(copy_label)
                                    .on_click(
                                        cx.listener(|s, _, w, cx| Self::copy_certificate(s, w, cx)),
                                    ),
                            ),
                    );
                    if local && self.pair.is_some() && self.cert_image.is_some() {
                        actions = actions.child(
                            Button::new("cert-toggle")
                                .h_8()
                                .label(s.t("View certificate", "查看证书"))
                                .disabled(self.busy.is_some())
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.pages.devices.toggle_certificate(w, cx)
                                })),
                        );
                    }
                } else {
                    description = description.child(hint(
                        s.t(
                            "Start the HTTP proxy and connect to a LAN to share a link.",
                            "请启动 HTTP 代理并连接局域网以显示链接。",
                        ),
                        cx,
                    ));
                }
                description = description.child(hint(
                    s.t(
                        "Verify the fingerprint independently. Remove trust after testing.",
                        "独立核对指纹，测试后移除信任。",
                    ),
                    cx,
                ));
                let displayed = pem.clone();
                actions = actions.child(
                    Button::new("cert-export")
                        .h_8()
                        .label(s.t("Export PEM…", "导出 PEM…"))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            Self::export(s, w, cx, displayed.clone())
                        })),
                );
            }
        }
        if let Some((_, time)) = resume {
            actions = actions.child(hint(
                format!("{} {time}", s.t("Pairing expires in", "配对剩余")),
                cx,
            ));
        }
        let mut row = h_flex().items_start().gap_3().when(local, |v| {
            v.pt_3().border_t_1().border_color(cx.theme().border)
        });
        // While the pairing QR is on screen, keep one scannable code at a time;
        // the link, copy button and "View certificate" entry stay available here.
        if let Some(image) = &self.cert_image
            && (!local || self.pair.is_none())
        {
            row = row.child(qr_image(
                image.clone(),
                s.t("Certificate download QR code", "证书下载码"),
                if narrow { 100. } else { 136. },
                w,
            ));
        }
        if local && !narrow {
            row.child(description)
                .child(actions.flex_shrink_0().justify_end())
        } else {
            row.child(description.child(actions))
        }
    }

    fn export(s: &Workspace, w: &Window, cx: &mut Cx, displayed: Arc<[u8]>) {
        let reply = cx.prompt_for_new_path(
            &dirs::download_dir().unwrap_or_default(),
            Some("qianlier-ca.pem"),
        );
        let locale = s.locale();
        let backend = s.backend.clone();
        let task = async move {
            let prompt_error = locale.text("Could not select a destination.", "无法选择保存路径。");
            let Some(path) = reply
                .await
                .map_err(|_| prompt_error)?
                .map_err(|_| prompt_error)?
            else {
                return Ok(None);
            };
            Ok(Some(tunnel::export_device_certificate(
                &backend.state,
                &displayed,
                &path,
            )))
        };
        s.run(w, cx, task, |s, result, w, cx| {
            use tunnel::ExportError;
            let message = match result {
                None => return,
                Some(Ok(())) => {
                    return w.push_notification(
                        s.t("Public certificate exported.", "公开证书已导出。"),
                        cx,
                    );
                }
                Some(Err(ExportError::Changed)) => {
                    if s.route == Route::Devices {
                        s.pages.devices.clear_certificate(w, cx);
                        Self::refresh(s, w, cx);
                    }
                    s.t(
                        "The certificate changed or is unavailable. Review it before exporting.",
                        "证书已更改或不可用，请重新核对后导出。",
                    )
                }
                Some(Err(ExportError::Blocked)) => {
                    return w.push_notification(
                        s.t(
                            "Certificate export is unavailable in this fixture.",
                            "测试夹具中不可导出证书。",
                        ),
                        cx,
                    );
                }
                Some(Err(ExportError::Exists)) => s.t(
                    "File already exists. Choose a new name.",
                    "文件已存在，请使用其他文件名。",
                ),
                Some(Err(ExportError::Write)) => s.t(
                    "Cannot write the certificate. Check the destination.",
                    "无法写入证书，请检查保存路径。",
                ),
            };
            s.alert(message, w, cx);
        });
    }
}

#[cfg(test)]
mod focused_unit_tests {
    use super::{
        activity_label, cancel_reveal, clamped_vertical_offset, reveal_request_is_current,
        vertical_reveal_delta,
    };
    use gpui_kit::px;

    #[test]
    fn device_activity_labels_distinguish_current_counts_and_offline() {
        assert_eq!(activity_label(false, 0, 0, false), "—");
        assert_eq!(
            activity_label(true, 0, 0, false),
            "0 current sessions · 0 active streams"
        );
        assert_eq!(
            activity_label(true, 1, 1, false),
            "1 current session · 1 active stream"
        );
        assert_eq!(
            activity_label(true, 3, 12, false),
            "3 current sessions · 12 active streams"
        );
        assert_eq!(activity_label(true, 0, 0, true), "当前会话 0 · 活动流 0");
        assert_eq!(activity_label(true, 1, 1, true), "当前会话 1 · 活动流 1");
        assert_eq!(activity_label(true, 3, 12, true), "当前会话 3 · 活动流 12");
    }

    #[test]
    fn focused_rows_reveal_minimally_in_both_directions() {
        assert_eq!(
            vertical_reveal_delta(px(120.), px(180.), px(100.), px(300.)),
            px(0.)
        );
        assert_eq!(
            vertical_reveal_delta(px(80.), px(160.), px(100.), px(300.)),
            px(20.)
        );
        assert_eq!(
            vertical_reveal_delta(px(250.), px(330.), px(100.), px(300.)),
            px(-30.)
        );
        assert_eq!(
            clamped_vertical_offset(px(-50.), px(20.), px(200.)),
            px(-30.)
        );
        assert_eq!(
            clamped_vertical_offset(px(-50.), px(-500.), px(200.)),
            px(-200.)
        );
        assert_eq!(clamped_vertical_offset(px(-50.), px(80.), px(200.)), px(0.));
    }

    #[test]
    fn reveal_requests_keep_identity_and_cancel_on_focus_or_user_scroll() {
        assert!(reveal_request_is_current("device-b", "device-b", true));
        assert!(!reveal_request_is_current("device-a", "device-b", true));
        assert!(!reveal_request_is_current("device-b", "device-b", false));
        let offset_before_layout = px(-360.);
        let offset_after_max_shrinks =
            clamped_vertical_offset(offset_before_layout, px(0.), px(240.));
        assert_ne!(offset_before_layout, offset_after_max_shrinks);
        // Layout-driven offset clamping does not invalidate a focused ID request.
        assert!(reveal_request_is_current("device-b", "device-b", true));
        assert_eq!(
            clamped_vertical_offset(offset_after_max_shrinks, px(18.), px(240.)),
            px(-222.)
        );

        let mut pending = Some("device-b".to_string());
        cancel_reveal(&mut pending, Some("device-a"));
        assert_eq!(pending.as_deref(), Some("device-b"));
        cancel_reveal(&mut pending, None);
        assert_eq!(pending, None);
    }
}
