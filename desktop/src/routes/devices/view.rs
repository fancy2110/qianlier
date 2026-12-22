use super::*;
use crate::ui::{Glyph, icon};
use gpui_kit::component::{
    empty::Empty,
    form::{field as input_field, v_form},
    toolbar::Toolbar,
};

fn title(text: &'static str) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text)
}
fn field(id: &'static str, label: &'static str, value: &Entity<InputState>, busy: bool) -> Div {
    div().min_w_0().child(
        v_form().small().label_text_size(rems(0.75)).child(
            input_field().gap_0().label(label).child(
                Input::new(value)
                    .id(id)
                    .aria_label(label)
                    .small()
                    .disabled(busy),
            ),
        ),
    )
}

impl State {
    pub(super) fn page(&self, s: &Workspace, w: &Window, cx: &mut Cx) -> AnyElement {
        let tools = command_bar(w, cx)
            .child(title(s.t("Gateway", "网关")))
            .when_some(self.snapshot.as_ref(), |bar, snapshot| {
                let status = &snapshot.status;
                let label = match status.state.as_str() {
                    "listening" => s.t("Listening", "监听中"),
                    "connected" => s.t("Connected", "已连接"),
                    "pairing" => s.t("Pairing", "配对中"),
                    "failed" => s.t("Start failed", "启动失败"),
                    "starting" => s.t("Starting…", "正在启动…"),
                    "stopping" => s.t("Stopping…", "正在停止…"),
                    _ => s.t("Stopped", "已停止"),
                };
                bar.child(
                    caption(label, cx)
                        .when(snapshot.listening(), |v| v.text_color(cx.theme().success))
                        .when(status.state == "failed", |v| {
                            v.text_color(cx.theme().danger)
                        }),
                )
            })
            .child(div().flex_1())
            .child(
                Toolbar::new("gateway-tools")
                    .small()
                    .p_0()
                    .min_h_0()
                    .child(
                        button("vpn-diagnostics", s.t("VPN diagnostics", "VPN 诊断"))
                            .icon(icon(Glyph::Shield))
                            .on_click(cx.listener(|s, _, w, cx| s.navigate(Route::Vpn, w, cx))),
                    )
                    .child(
                        button("devices-refresh", s.t("Refresh", "刷新"))
                            .icon(icon(Glyph::RefreshCw))
                            .disabled(self.busy || self.read.is_some())
                            .on_click(cx.listener(|s, _, w, cx| Self::refresh(s, w, cx))),
                    ),
            );
        let mut content = v_flex().gap_3().p_3().w_full().max_w(rems(58.));
        if let (Some(snapshot), Some(bind)) = (&self.snapshot, &self.bind) {
            if snapshot.status.unsaved_devices {
                content = content.child(
                    v_flex().items_start().gap_1()
                        .child(div().text_color(cx.theme().danger).child(s.t(
                            "Unsaved authorizations. Restarting may restore revoked access. Retry before quitting.",
                            "授权未保存，重启可能恢复旧授权。请在退出前重试。",
                        )))
                        .child(button("devices-retry-save", s.t("Retry save", "重试保存"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, w, cx| Self::perform(s, w, cx, Action::RetrySave)))),
                );
            }
            if let Some(pair) = &self.pair {
                content = content.child(self.pairing(s, pair, cx));
            }
            content = content.child(self.gateway(s, snapshot, bind, cx));
            content = content
                .child(self.devices(s, snapshot, cx))
                .child(self.certificate(s, snapshot, cx));
        } else if self.error.is_none() {
            content = content.child(s.t("Checking the gateway…", "正在检查网关…"));
        }
        v_flex()
            .size_full()
            .min_h_0()
            .child(tools)
            .when_some(self.error.as_ref(), |v, error| {
                v.child(
                    div()
                        .id("device-error")
                        .max_h_16()
                        .overflow_y_scroll()
                        .child(
                            div()
                                .px_3()
                                .pt_2()
                                .text_color(cx.theme().danger)
                                .child(error.clone()),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .id(if self.pair.is_some() {
                        "pairing-scroll"
                    } else {
                        "devices-scroll"
                    })
                    .child(content),
            )
            .into_any_element()
    }

    fn gateway(&self, s: &Workspace, snapshot: &Snapshot, bind: &Bind, cx: &mut Cx) -> Div {
        let status = &snapshot.status;
        let disabled = self.busy || matches!(status.state.as_str(), "starting" | "stopping");
        let mut section = v_flex().gap_2();
        if snapshot.listening() {
            section = section.child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(format!("{}:{}", status.host, status.port)),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("gateway-stop")
                            .ghost()
                            .small()
                            .disabled(disabled)
                            .label(s.t("Stop", "停止网关"))
                            .on_click(
                                cx.listener(|s, _, w, cx| Self::perform(s, w, cx, Action::Stop)),
                            ),
                    )
                    .when(self.pair.is_none(), |row| {
                        row.child(
                            Button::new("pair-start")
                                .icon(icon(Glyph::Smartphone))
                                .small()
                                .disabled(disabled)
                                .label(s.t("Pair device…", "配对设备…"))
                                .on_click(
                                    cx.listener(|s, _, w, cx| {
                                        Self::perform(s, w, cx, Action::Pair)
                                    }),
                                ),
                        )
                    }),
            );
            section = section.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(s.t(
                        "Stopping closes tunnels and keeps authorizations.",
                        "停止将断开所有隧道，保留授权。",
                    )),
            );
        } else {
            let start = Button::new("gateway-start")
                .icon(icon(Glyph::Play))
                .small()
                .disabled(disabled)
                .label(s.t("Start", "启动网关"))
                .on_click(cx.listener(|s, _, w, cx| Self::start(s, w, cx)));
            let row = h_flex()
                .gap_2()
                .items_end()
                .flex_wrap()
                .child(
                    field(
                        "gateway-host",
                        s.t("Bind IPv4", "绑定 IPv4"),
                        &bind.host,
                        disabled,
                    )
                    .w_40(),
                )
                .child(field("gateway-port", s.t("Port", "端口"), &bind.port, disabled).w_24())
                .child(start);
            let hint = s.t(
                "127.0.0.1 is local only. Use LAN addresses only on trusted test networks.",
                "127.0.0.1 仅限本机连接。仅在可信的测试网络上使用局域网地址。",
            );
            section = section.child(row).child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(hint),
            );
        }
        section
    }

    fn pairing(&self, s: &Workspace, pair: &Pairing, cx: &mut Cx) -> Div {
        let remaining = pair
            .lease
            .deadline
            .saturating_duration_since(Instant::now())
            .as_secs_f64()
            .ceil() as u64;
        if remaining == 0 {
            return div().child(s.t("Code expired", "配对码已过期"));
        }
        let disabled = self.busy;
        let form = v_flex()
            .gap_2()
            .min_w_56()
            .flex_1()
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(title(s.t("Verify on device", "在设备上核对")))
                    .child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .font_weight(FontWeight::BOLD)
                            .child(pair.lease.code.clone()),
                    )
                    .child(caption(format!("{remaining} s"), cx)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        field("pair-id", s.t("Device ID", "设备 ID"), &pair.id, disabled)
                            .flex_1()
                            .min_w_24(),
                    )
                    .child(
                        field(
                            "pair-name",
                            s.t("Device name", "设备名称"),
                            &pair.name,
                            disabled,
                        )
                        .flex_1()
                        .min_w_24(),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .items_end()
                    .child(
                        field(
                            "pair-code",
                            s.t("Six-digit code", "六位配对码"),
                            &pair.code,
                            disabled,
                        )
                        .w_24(),
                    )
                    .child(
                        Button::new("pair-confirm")
                            .primary()
                            .small()
                            .disabled(disabled)
                            .label(s.t("Authorize", "确认授权"))
                            .on_click(cx.listener(|s, _, w, cx| Self::confirm(s, w, cx))),
                    )
                    .child(
                        button("pair-cancel", s.t("Cancel", "取消"))
                            .disabled(disabled)
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.pages.devices.cancel_pair(w, cx);
                                s.pages.devices.error = None;
                                Self::refresh(s, w, cx);
                            })),
                    ),
            );
        v_flex()
            .gap_1()
            .pb_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_3()
                    .flex_wrap()
                    .items_start()
                    .child(form)
                    .when_some(pair.image.clone(), |row, image| {
                        row.child(img(image).size(rems(9.)).flex_shrink_0())
                    }),
            )
            .when(pair.image.is_none(), |col| {
                col.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(s.t(
                            "No LAN QR available. Use manual pairing for a local connection.",
                            "暂无可用的局域网二维码，本机连接请手动配对。",
                        )),
                )
            })
    }

    fn devices(&self, s: &Workspace, snapshot: &Snapshot, cx: &mut Cx) -> Div {
        let mut section = section(cx).child(title(s.t("Authorized devices", "已授权设备")));
        if snapshot.status.devices.is_empty() {
            section = section.child(Empty::new().p_0().items_start().text_left().child(caption(
                if snapshot.listening() {
                    s.t(
                        "No devices yet. Choose Pair device to authorize one.",
                        "暂无设备。选择「配对设备」开始授权。",
                    )
                } else {
                    s.t(
                        "Start the gateway to pair your first device.",
                        "启动网关后即可配对首台设备。",
                    )
                },
                cx,
            )));
        }
        for device in &snapshot.status.devices {
            let id = device.device_id.clone();
            let name = device.device_name.clone();
            let at = device.paired_at.clone();
            let visit = self.visit;
            let status = if device.connected {
                let count = device.session_count;
                let streams = device.active_streams;
                let recv = device.bytes_received;
                let sent = device.bytes_sent;
                match s.locale() {
                    Locale::ZhCn => {
                        format!(
                            "在线 · {count} 会话 · {streams} 流 · 接收 {recv} B · 发送 {sent} B"
                        )
                    }
                    Locale::En => format!(
                        "Online · Sessions {count} · Streams {streams} · RX {recv} B · TX {sent} B"
                    ),
                }
            } else {
                s.t("Offline · Authorized", "离线 · 授权保留").to_string()
            };
            let full = format!("{name} · {id}");
            let identity = v_flex()
                .id(format!("identity-{id}"))
                .min_w_0()
                .flex_1()
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(name.clone()),
                        )
                        .child(
                            caption(id.clone(), cx)
                                .font_family(cx.theme().mono_font_family.clone())
                                .min_w_0()
                                .truncate(),
                        ),
                )
                .child(
                    caption(status, cx)
                        .when(device.connected, |v| v.text_color(cx.theme().foreground)),
                )
                .tooltip(move |w, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(full.clone()).build(w, cx)
                });
            let revoke = Button::new(SharedString::from(format!("revoke-{id}")))
                .small()
                .ghost()
                .label(s.t("Revoke…", "撤销授权…"))
                .accessibility_label(format!("{} {name}", s.t("Revoke access for", "撤销授权")))
                .disabled(self.busy)
                .on_click(cx.listener(move |s, _, w, cx| {
                    if s.pages.devices.visit == visit {
                        Self::confirm_revoke(s, &name, id.clone(), at.clone(), w, cx);
                    }
                }));
            section = section.child(h_flex().gap_2().child(identity).child(revoke));
        }
        section
    }

    fn confirm_revoke(
        s: &Workspace,
        name: &str,
        id: String,
        at: String,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let view = cx.weak_entity();
        let locale = s.locale();
        let visit = s.pages.devices.visit;
        let question = match locale {
            Locale::ZhCn => format!("撤销「{name}」的授权？"),
            Locale::En => format!("Revoke access for “{name}”?"),
        };
        let detail = format!(
            "ID {id}\n{}",
            locale.text(
                "All its tunnels will close. Reconnecting requires pairing again.",
                "该设备的所有隧道都将断开。再次连接需重新配对。",
            )
        );
        w.open_alert_dialog(cx, move |alert, _, _| {
            let (id, at, view) = (id.clone(), at.clone(), view.clone());
            alert
                .confirm()
                .title(question.clone())
                .description(detail.clone())
                .cancel_text(locale.text("Cancel", "取消"))
                .ok_text(locale.text("Revoke", "撤销授权"))
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, w, cx| {
                    if let Err(error) = view.update(cx, |s, cx| {
                        if s.pages.devices.visit == visit {
                            Self::perform(s, w, cx, Action::Revoke(id.clone(), at.clone()));
                        }
                    }) {
                        eprintln!("Devices window closed: {error}");
                    }
                    true
                })
        });
    }

    fn certificate(&self, s: &Workspace, snapshot: &Snapshot, cx: &mut Cx) -> Div {
        let section = section(cx).child(title(s.t("Public root certificate", "公开根证书")));
        match &snapshot.certificate {
            Certificate::Missing => section.child(s.t(
                "No certificate. Set up the CA in Settings before installing it on a test device.",
                "尚无证书。请先在设置中配置 CA，再安装到测试设备。",
            )),
            Certificate::Unavailable => section.child(s.t(
                "Cannot verify the public certificate. Check CA settings.",
                "无法校验公开证书，请检查 CA 设置。",
            )),
            Certificate::Ready { pem, url } => {
                let displayed = pem.clone();

                let hint = url.clone().unwrap_or_else(|| {
                    s.t(
                        "Start the HTTP proxy and connect to a LAN to share a link.",
                        "请启动 HTTP 代理并连接局域网以显示链接。",
                    )
                    .into()
                });
                let export = Button::new("cert-export")
                    .ghost()
                    .icon(icon(Glyph::Download))
                    .small()
                    .label(s.t("Export PEM…", "导出 PEM…"))
                    .on_click(
                        cx.listener(move |s, _, w, cx| Self::export(s, w, cx, displayed.clone())),
                    );
                let guidance = s.t(
                    "Verify before trusting. Remove trust after testing.",
                    "信任前核对证书，测试后移除信任。",
                );
                let sharing = v_flex()
                    .flex_1()
                    .min_w_56()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .when(url.is_some(), |row| {
                                row.font_family(cx.theme().mono_font_family.clone())
                            })
                            .child(hint),
                    )
                    .child(export)
                    .child(caption(guidance, cx));
                section.child(
                    h_flex()
                        .gap_3()
                        .flex_wrap()
                        .items_start()
                        .child(sharing)
                        .when_some(self.cert_image.clone(), |row, image| {
                            row.child(img(image).size(rems(9.)).flex_shrink_0())
                        }),
                )
            }
        }
    }

    fn export(s: &Workspace, w: &Window, cx: &mut Cx, displayed: Arc<[u8]>) {
        let reply = cx.prompt_for_new_path(
            &dirs::download_dir().unwrap_or_default(),
            Some("qianlier-ca.pem"),
        );
        let locale = s.locale();
        let task = async move {
            let prompt_error = locale.text("Could not select a destination.", "无法选择保存路径。");
            let Some(path) = reply
                .await
                .map_err(|_| prompt_error)?
                .map_err(|_| prompt_error)?
            else {
                return Ok(None);
            };
            Ok(Some(tunnel::export_device_certificate(&displayed, &path)))
        };
        s.run(w, cx, task, |s, result, w, cx| {
            use tunnel::ExportError;
            let message = match result {
                None => return,
                Some(Ok(())) => s.t("Public certificate exported.", "公开证书已导出。"),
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
                Some(Err(ExportError::Exists)) => s.t(
                    "File already exists. Choose a new name.",
                    "文件已存在，请使用其他文件名。",
                ),
                Some(Err(ExportError::Write)) => s.t(
                    "Cannot write the certificate. Check the destination.",
                    "无法写入证书，请检查保存路径。",
                ),
            };
            w.push_notification(message, cx);
        });
    }
}
