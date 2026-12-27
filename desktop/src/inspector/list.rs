use super::*;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::empty::Empty;
use ui::{Glyph, icon, icon_button, unit};

// Let only the prefix shrink. The right-hand label keeps the public suffix
// and, crucially, the non-default port even in a deeply indented tree.
fn authority_parts(host: &str) -> (&str, &str) {
    let cut = host.char_indices().rev().nth(8).map_or(0, |(i, _)| i);
    host.split_at(cut)
}

fn session_height(w: &Window) -> f32 {
    if w.viewport_size().height <= w.rem_size() * 37.5 {
        46.
    } else {
        47.
    }
}

// Compute against this frame's geometry, including fractional wheel offsets.
// The list still measures and renders only its visible range.
struct PinnedSelection {
    owner: WeakEntity<Workspace>,
    ix: usize,
}

impl UniformListDecoration for PinnedSelection {
    fn compute(
        &self,
        _: std::ops::Range<usize>,
        bounds: Bounds<Pixels>,
        offset: Point<Pixels>,
        height: Pixels,
        _: usize,
        w: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let y = height * self.ix as f32 + offset.y;
        let bottom = (bounds.size.height - height).max(Pixels::ZERO);
        if (Pixels::ZERO..=bottom).contains(&y) {
            return div().into_any_element();
        }
        let Some(owner) = self.owner.upgrade() else {
            return div().into_any_element();
        };
        owner.update(cx, |s, cx| {
            if s.ins.selected_ix != Some(self.ix) {
                return div().into_any_element();
            }
            div()
                .id("pinned-session")
                .relative()
                .top(y.clamp(Pixels::ZERO, bottom) - offset.y)
                .w(bounds.size.width)
                .h(height)
                .bg(cx.theme().background)
                .occlude()
                .child(s.row(self.ix, false, false, w, cx))
                .into_any_element()
        })
    }
}

pub(super) fn status_color(code: Option<u16>, cx: &App) -> Hsla {
    match code.map(|v| v / 100) {
        Some(2) => cx.theme().success,
        Some(3) => cx.theme().info,
        Some(4) => cx.theme().warning,
        Some(5) => cx.theme().danger,
        _ => cx.theme().muted_foreground,
    }
}

pub(super) fn method_color(method: &str, cx: &App) -> Hsla {
    match method {
        "GET" | "HEAD" => cx.theme().info,
        _ => cx.theme().foreground,
    }
}

fn protocol_color(protocol: &str, cx: &App) -> Hsla {
    match protocol {
        "UDP" => cx.theme().warning,
        "TLS" | "TLSv13" | "HTTPS" | "QUIC" => cx.theme().success,
        "DNS" => ui::palette(cx).code_key,
        "TCP" => cx.theme().info,
        "ICMP" => cx.theme().danger,
        _ => cx.theme().foreground,
    }
}

// The header and packet row share all seven tracks. At minimum width
// endpoints move to a second line instead of compressing into tiny columns.
fn packet_grid(values: [String; 7], narrow: bool, header: bool, cx: &App) -> Div {
    let mut line = h_flex()
        .w_full()
        .min_w_0()
        .when(header, |line| line.font_weight(FontWeight::MEDIUM))
        .when(!header, |line| {
            line.font_family(cx.theme().mono_font_family.clone())
        })
        .text_size(unit(12.));
    let widths = if narrow {
        [42., 119., 0., 0., 72., 58., 0.]
    } else {
        [56., 124., 0., 0., 92., 76., 88.]
    };
    for (ix, value) in values.into_iter().enumerate() {
        if narrow && matches!(ix, 2 | 3) {
            continue;
        }
        let width = widths[ix];
        let mut cell = div()
            .truncate()
            .min_w_0()
            .when(ix != 6, |c| c.pr_2())
            .when(matches!(ix, 0 | 5 | 6), |c| c.text_right())
            .when(width > 0., |c| c.w(unit(width)).flex_shrink_0())
            .when(width == 0., |c| c.flex_1());
        if !header && ix == 4 {
            cell = cell.text_color(protocol_color(&value, cx));
        }
        if header || ix == 0 {
            cell = cell.text_color(cx.theme().muted_foreground);
        }
        let cell = cell.child(value);
        #[cfg(test)]
        let cell = cell
            .id((
                if header {
                    "packet-heading"
                } else {
                    "packet-cell"
                },
                ix,
            ))
            .test_support();
        line = line.child(cell);
    }
    line
}

#[derive(Clone, Copy)]
pub(super) enum RowAction {
    CopyUrl,
    InspectUrl,
    Export,
    Favorite,
    Curl,
    Replay,
    Tags,
    Notes,
}

impl Workspace {
    fn open_row_action(&mut self, id: &str, action: RowAction, w: &mut Window, cx: &mut Cx) {
        if self.route != Route::Proxy || !self.ins.rows.iter().any(|r| r.id == id) {
            self.alert(self.t("Session no longer in list", "会话已移出列表"), w, cx);
            return;
        }
        self.ins.filters.open = false;
        self.select_detail(id.to_owned(), w, cx);
        if self.ins.record.is_some() {
            self.run_row_action(action, w, cx);
        } else {
            self.ins.pending_action = Some(action);
        }
    }

    pub(super) fn run_row_action(&mut self, action: RowAction, w: &mut Window, cx: &mut Cx) {
        match action {
            RowAction::Favorite => self.toggle_favorite(&self.ins.selected.clone(), w, cx),
            RowAction::Export => {
                self.har_selection(false, Some(vec![self.ins.selected.clone()]), w, cx)
            }
            RowAction::InspectUrl => {
                if let Some(r) = self.ins.record.as_ref().and_then(|r| r.as_proxy()) {
                    self.inspect_text(self.t("Full URL", "完整网址"), request_url(r), w, cx);
                }
            }
            RowAction::CopyUrl => {
                if let Some(r) = self.ins.record.as_ref().and_then(|r| r.as_proxy()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(request_url(r)));
                    self.proxy_feedback(self.t("URL copied", "已复制 URL"), w, cx);
                }
            }
            RowAction::Curl => self.copy_curl(w, cx),
            RowAction::Replay => self.replay_selected(w, cx),
            RowAction::Tags | RowAction::Notes => {
                self.ins.show_details = true;
                self.select_detail_tab(
                    if matches!(action, RowAction::Tags) {
                        6
                    } else {
                        7
                    },
                    w,
                    cx,
                );
                cx.notify();
            }
        }
    }

    fn row_allowlist_button(&self, row: &Row, cx: &Cx) -> Button {
        let target = AllowlistTarget::from_request(
            row.host.as_deref(),
            row.url.as_deref().unwrap_or(row.title.as_str()),
        );
        let locale = self.locale();
        let id = format!("allowlist-{}", row.id);
        match target {
            AllowlistTarget::Host(host) if target.listed(&self.settings) => {
                let label = locale.text(
                    "Already in HTTPS decryption allowlist",
                    "已加入 HTTPS 解密白名单",
                );
                let tip = format!("{label} · {host}");
                Button::new(id)
                    .xsmall()
                    .size_5()
                    .ghost()
                    .icon(ui::icon(ui::Glyph::Check).size_3())
                    .toggled(true)
                    .bg(cx.theme().secondary)
                    .text_color(cx.theme().foreground)
                    .disabled(true)
                    .accessibility_label(tip.clone())
                    .tooltip_show_delay(Duration::from_millis(420))
                    .tooltip(tip)
            }
            AllowlistTarget::Host(host) => {
                let label =
                    locale.text("Add to HTTPS decryption allowlist", "加入 HTTPS 解密白名单");
                let tip = format!("{label} · {host}");
                Button::new(id)
                    .xsmall()
                    .size_5()
                    .ghost()
                    .icon(ui::icon(ui::Glyph::LockOpen).size_3())
                    .disabled(self.ssl_busy)
                    .accessibility_label(tip.clone())
                    .tooltip_show_delay(Duration::from_millis(420))
                    .tooltip(tip)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        cx.stop_propagation();
                        s.change_ssl_host(host.clone(), false, w, cx);
                    }))
            }
            AllowlistTarget::Ipv6Literal(_) | AllowlistTarget::Invalid => {
                let tip = target.reason(locale).unwrap_or_default().to_owned();
                Button::new(id)
                    .xsmall()
                    .size_5()
                    .ghost()
                    .icon(ui::icon(ui::Glyph::LockOpen).size_3())
                    .disabled(true)
                    .accessibility_label(tip.clone())
                    .tooltip_show_delay(Duration::from_millis(420))
                    .tooltip(tip)
            }
        }
    }

    fn row(
        &self,
        ix: usize,
        narrow: bool,
        grouped: bool,
        w: &Window,
        cx: &mut Cx,
    ) -> impl IntoElement + use<> {
        let r = &self.ins.rows[ix];
        let selected = r.id == self.ins.selected;
        let id = r.id.clone();
        let menu_id = id.clone();
        let mut row = h_flex()
            .id(SharedString::from(id.clone()))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .aria_selected(selected)
            .when(r.record_type == "Proxy", |v| {
                v.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, _, w, cx| {
                        s.select(&menu_id, w, cx);
                    }),
                )
            })
            .when(selected, |d| {
                d.bg(cx.theme().secondary).rounded(cx.theme().radius)
            })
            .when(!selected, |d| d.hover(|v| v.bg(cx.theme().list_hover)))
            .on_click(cx.listener(move |s, _, w, cx| {
                w.focus(&s.list_focus, cx);
                s.select(&id, w, cx);
            }));
        let url = r.url.as_deref().unwrap_or(&r.title);
        let passthrough = r.record_type == "Proxy"
            && r.method.as_deref() == Some("CONNECT")
            && r.inspection == Some(proxy::InspectionMode::TlsPassthrough);
        if let Some(raw) = &r.capture {
            let ms = raw.timestamp.rem_euclid(86_400_000);
            let time = format!(
                "{:02}:{:02}:{:02}.{:03}",
                ms / 3_600_000,
                ms / 60_000 % 60,
                ms / 1000 % 60,
                ms % 1000
            );
            let seq = packet_number(&r.id).unwrap_or("—");
            let size = r.response_size.unwrap_or_default().to_string();
            let cells = packet_grid(
                [
                    seq.to_owned(),
                    time.clone(),
                    raw.source.clone(),
                    raw.destination.clone(),
                    r.protocol.clone(),
                    size.clone(),
                    r.captured_length
                        .map_or_else(|| "—".into(), |len| len.to_string()),
                ],
                narrow,
                false,
                cx,
            );
            row = row
                .h(unit(if narrow { 44. } else { 30. }))
                .border_b_1()
                .border_color(cx.theme().table_row_border)
                .aria_label(format!(
                    "{seq} {time} {} → {} {} {size} B",
                    raw.source, raw.destination, r.protocol
                ))
                .child(
                    v_flex()
                        .pl(unit(12.))
                        .pr_3()
                        .flex_1()
                        .min_w_0()
                        .child(cells)
                        .when(narrow, |d| {
                            d.child(
                                div()
                                    .text_size(unit(11.))
                                    .truncate()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{} → {}", raw.source, raw.destination)),
                            )
                        }),
                );
        } else {
            let method = r.method.as_deref().unwrap_or_default();
            let status = r.status_code.map_or_else(|| "—".into(), |n| n.to_string());
            row = row
                .group("proxy-row")
                .rounded(unit(8.))
                .when(selected, |v| v.hover(|v| v.bg(cx.theme().secondary_active)))
                .h(unit(session_height(w)))
                .pr_3()
                .pl(unit(11.))
                .text_xs()
                .aria_label(format!(
                    "{method} {status} {url} · {}{}",
                    r.origin(self.locale()),
                    if passthrough {
                        format!(
                            " · {}",
                            self.t(
                                "TLS pass-through, not decrypted: no URL, request or response content",
                                "TLS 透传，未解密，没有 URL、请求或响应内容",
                            )
                        )
                    } else {
                        String::new()
                    }
                ));
            if r.record_type == "Group" {
                let closed =
                    r.id.strip_prefix("group-")
                        .is_some_and(|key| self.ins.groups.folded.contains_key(key));
                let host = r
                    .host
                    .as_deref()
                    .and_then(commands::ssl_proxying::normalize_host)
                    .filter(|_| r.depth == 0);
                let title = if r.added > 0 {
                    format!("{} · {}  +{}", r.title, r.count, r.added)
                } else {
                    format!("{} · {}", r.title, r.count)
                };
                let group_id = r.id.clone();
                row = row
                    .tab_stop(true)
                    .aria_expanded(!closed)
                    .aria_label(title.clone())
                    .pl(unit(8. + 14. * r.depth as f32))
                    .when(r.depth == 0 && !selected, |v| v.bg(cx.theme().sidebar))
                    .focus_visible(|v| v.border_1().border_color(cx.theme().ring))
                    .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                        let key = e.keystroke.key.as_str();
                        if matches!(key, "enter" | "space")
                            || (key == "left" && !closed)
                            || (key == "right" && closed)
                        {
                            s.select(&group_id, w, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .gap_1()
                    .child(icon(if closed {
                        Glyph::ChevronRight
                    } else {
                        Glyph::ChevronDown
                    }))
                    .when(r.depth > 0, |v| {
                        v.child(icon(Glyph::ListTree).text_color(cx.theme().muted_foreground))
                    })
                    .child(
                        div()
                            .truncate()
                            .when(r.depth == 0, |d| {
                                d.font_weight(FontWeight::SEMIBOLD).text_size(unit(13.))
                            })
                            .when(r.depth > 0, |d| {
                                d.font_family(cx.theme().mono_font_family.clone())
                            })
                            .flex_1()
                            .min_w_0()
                            .child(r.title.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(cx.theme().muted_foreground)
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(r.count.to_string()),
                    )
                    .when(r.added > 0, |v| {
                        v.child(
                            div()
                                .flex_shrink_0()
                                .text_color(cx.theme().info)
                                .child(format!("+{}", r.added)),
                        )
                    })
                    .when_some(host, |v, host| {
                        let enabled = self.settings.ssl_proxying_hosts.contains(&host);
                        let label = if enabled {
                            self.t("Remove SSL host", "移除 SSL 主机")
                        } else {
                            self.t("Add SSL host", "添加 SSL 主机")
                        };
                        let tip = format!("{label} · {host}");
                        v.child(
                            Button::new(format!("listen-{host}"))
                                .xsmall()
                                .ghost()
                                .px_1()
                                .label(if enabled {
                                    self.t("Listed", "已加入")
                                } else {
                                    self.t("Listen", "监听")
                                })
                                .toggled(enabled)
                                .when(enabled, |b| {
                                    b.bg(cx.theme().secondary).text_color(cx.theme().foreground)
                                })
                                .accessibility_label(tip.clone())
                                .tooltip(tip)
                                .disabled(self.ssl_busy)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    cx.stop_propagation();
                                    s.change_ssl_host(host.clone(), enabled, w, cx);
                                })),
                        )
                    });
            } else {
                let secure = r.protocol_label() == "HTTPS";
                let marked = self.ins.filters.favorites.contains(&r.id);
                let stripped = without_http_scheme(url);
                let split = stripped.find(['/', '?']).unwrap_or(stripped.len());
                let (authority, path) = stripped.split_at(split);
                let host = if authority.is_empty() {
                    r.host.as_deref().unwrap_or_default()
                } else {
                    authority
                };
                let path = if method == "CONNECT" {
                    match (r.inspection, r.status_code) {
                        (Some(proxy::InspectionMode::HttpsMitm), _) => {
                            self.t("TLS established", "TLS 已建立")
                        }
                        (Some(proxy::InspectionMode::TlsPassthrough), _) if r.tunnel_error => {
                            self.t("Tunnel error", "隧道错误")
                        }
                        (Some(proxy::InspectionMode::TlsPassthrough), _) => {
                            self.t("Pass-through", "直通")
                        }
                        (_, Some(525)) => self.t("TLS failed", "TLS 握手失败"),
                        _ => self.t("TLS tunnel", "TLS 隧道"),
                    }
                } else if path.is_empty() {
                    r.path.as_deref().filter(|p| !p.is_empty()).unwrap_or("/")
                } else {
                    path
                };
                let meta = r
                    .duration_ms
                    .map(|n| format!("{n} ms"))
                    .or_else(|| r.response_size.map(|n| format!("{n} B")));
                let mut tip = format!(
                    "{method} {url}\n{} · {}",
                    r.origin(self.locale()),
                    meta.as_deref().unwrap_or("—")
                );
                if passthrough {
                    tip.push('\n');
                    tip.push_str(self.t(
                        "TLS pass-through · not decrypted; no URL, request or response content",
                        "TLS 透传 · 未解密，没有 URL、请求或响应内容",
                    ));
                }
                let muted = cx.theme().muted_foreground;
                let grouped = grouped
                    && r.host
                        .as_deref()
                        .is_some_and(|key| key.eq_ignore_ascii_case(host));
                let path = if grouped && r.depth > 1 {
                    tree::directories(r)
                        .nth(r.depth - 2)
                        .and_then(|prefix| path.strip_prefix(prefix))
                        .unwrap_or(path)
                } else {
                    path
                };
                let (prefix, suffix) = authority_parts(host);
                let badge_count = r.tags.len()
                    + usize::from(r.graphql)
                    + usize::from(r.app_label.is_some() || r.app_id.is_some());
                let device = r
                    .device_hint
                    .clone()
                    .or_else(|| r.device_name.clone().map(Into::into));
                row = row
                    .relative()
                    .pl(unit(8. + 14. * r.depth as f32))
                    .gap_1()
                    .tooltip(move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                    })
                    .child(
                        v_flex()
                            .w(unit(if method.len() > 6 { 54. } else { 46. }))
                            .flex_shrink_0()
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(status_color(r.status_code, cx))
                                    .child(status),
                            )
                            .child(div().truncate().text_color(muted).child(method.to_owned())),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                h_flex().min_w_0().gap_1().child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(unit(13.))
                                        .font_weight(if selected {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .child(path.to_owned()),
                                ),
                            )
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .gap_1()
                                    .text_color(muted)
                                    .child(
                                        h_flex()
                                            .min_w_0()
                                            .flex_1()
                                            .overflow_hidden()
                                            .child(
                                                div().min_w_0().truncate().child(prefix.to_owned()),
                                            )
                                            .child(div().flex_shrink_0().child(suffix.to_owned())),
                                    )
                                    .when(badge_count > 0, |v| {
                                        v.child(
                                            div().flex_shrink_0().child(format!("+{badge_count}")),
                                        )
                                    })
                                    .when(secure, |v| {
                                        v.child(
                                            icon(
                                                if r.inspection
                                                    == Some(proxy::InspectionMode::HttpsMitm)
                                                {
                                                    Glyph::LockOpen
                                                } else {
                                                    Glyph::Lock
                                                },
                                            )
                                            .size_3(),
                                        )
                                    })
                                    .when(passthrough, |v| {
                                        v.child(self.row_allowlist_button(r, cx))
                                    })
                                    .when(r.replay_of.is_some(), |v| {
                                        v.child(icon(Glyph::RotateCw).size_3())
                                    }),
                            ),
                    )
                    .child(
                        v_flex()
                            .items_end()
                            .max_w(unit(80.))
                            .text_color(muted)
                            .child(
                                div()
                                    .truncate()
                                    .text_size(unit(12.))
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .children(meta),
                            )
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .max_w_full()
                                    .gap_0p5()
                                    .when(r.tunnel && device.is_none(), |v| {
                                        v.child(icon(Glyph::Smartphone).size_3())
                                    })
                                    .when_some(device, |v, hint| {
                                        v.child(
                                            div()
                                                .flex_shrink_0()
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .child(hint),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(format!("star-slot-{}", r.id))
                                            .flex_shrink_0()
                                            .when(!marked, |v| {
                                                v.opacity(0.)
                                                    .group_hover("proxy-row", |v| v.opacity(1.))
                                                    .in_focus(|v| v.opacity(1.))
                                            })
                                            .child(
                                                self.favorite_button(
                                                    format!("star-{}", r.id),
                                                    r.id.clone(),
                                                    cx,
                                                )
                                                .xsmall()
                                                .size_5(),
                                            ),
                                    ),
                            ),
                    );
            }
        }
        #[cfg(test)]
        let row = row.test_support();
        let label = if r.capture.is_some() {
            self.t("Copy destination", "复制目标")
        } else if r.record_type == "Group" {
            self.t("Copy host", "复制主机")
        } else {
            self.t("Copy URL", "复制 URL")
        };
        let value = if r.record_type == "Group" {
            r.host.clone().unwrap_or_default()
        } else {
            url.to_owned()
        };
        let owner = cx.weak_entity();
        let mark = (r.record_type == "Proxy").then(|| {
            let title = if self.ins.filters.favorites.contains(&r.id) {
                self.t("Unfavorite", "取消收藏")
            } else {
                self.t("Favorite", "收藏")
            };
            (r.id.clone(), title)
        });
        let host = r.host.clone().filter(|h| !h.is_empty());
        let ssl = host
            .as_deref()
            .filter(|_| r.protocol_label() == "HTTPS")
            .and_then(commands::ssl_proxying::normalize_host)
            .map(|host| {
                let enabled = self.settings.ssl_proxying_hosts.contains(&host);
                (host, enabled)
            });
        let locale = self.locale();
        let sending = self.ins.sending;
        row.context_menu(move |m, _, _| {
            let value = value.clone();
            let Some((key, title)) = mark.clone() else {
                return m.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(value.clone()))
                }));
            };
            let command = |label: &'static str, action: RowAction| {
                let owner = owner.clone();
                let key = key.clone();
                PopupMenuItem::new(label).on_click(move |_, w, cx| {
                    if let Some(owner) = owner.upgrade() {
                        owner.update(cx, |s, cx| s.open_row_action(&key, action, w, cx))
                    }
                })
            };
            let mut m = m
                .item(command(label, RowAction::CopyUrl))
                .item(command(
                    locale.text("Copy cURL…", "复制 cURL…"),
                    RowAction::Curl,
                ))
                .item(command(locale.text("Replay…", "重放…"), RowAction::Replay).disabled(sending))
                .separator()
                .item(command(
                    locale.text("Edit tags", "编辑标签"),
                    RowAction::Tags,
                ))
                .item(command(
                    locale.text("Edit notes", "编辑备注"),
                    RowAction::Notes,
                ));
            let mark_owner = owner.clone();
            let mark_key = key.clone();
            m = m.item(PopupMenuItem::new(title).on_click(move |_, w, cx| {
                if let Some(owner) = mark_owner.upgrade() {
                    owner.update(cx, |s, cx| s.toggle_favorite(&mark_key, w, cx))
                }
            }));
            if let Some(host) = host.clone() {
                let owner = owner.clone();
                m = m.item(
                    PopupMenuItem::new(locale.text("Filter by host", "按主机筛选")).on_click(
                        move |_, w, cx| {
                            if let Some(owner) = owner.upgrade() {
                                owner.update(cx, |s, cx| {
                                    s.reveal_search(cx);
                                    s.query.update(cx, |q, cx| q.set_value(host.clone(), w, cx));
                                    s.refresh(w, cx);
                                });
                            }
                        },
                    ),
                );
            }
            if let Some((host, enabled)) = ssl.clone() {
                let owner = owner.clone();
                let key = key.clone();
                let label = if enabled {
                    locale.text("Remove SSL host", "移除 SSL 主机")
                } else {
                    locale.text("Add SSL host", "添加 SSL 主机")
                };
                m = m.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                    if let Some(owner) = owner.upgrade() {
                        owner.update(cx, |s, cx| {
                            if s.ins.rows.iter().any(|r| r.id == key) {
                                s.select_detail(key.clone(), w, cx);
                                s.change_ssl_host(host.clone(), enabled, w, cx);
                            }
                        });
                    }
                }));
            }
            let owner = owner.clone();
            m.separator().item(
                PopupMenuItem::new(locale.text("Export HAR…", "导出 HAR…")).on_click(
                    move |_, w, cx| {
                        if let Some(owner) = owner.upgrade() {
                            owner.update(cx, |s, cx| {
                                s.har_selection(false, Some(vec![key.clone()]), w, cx)
                            })
                        }
                    },
                ),
            )
        })
    }

    fn list_keys(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let rows = &self.ins.rows;
        if rows.is_empty() || event.keystroke.modifiers.modified() {
            return;
        }
        let pos = self.ins.selected_ix;
        let last = rows.len() - 1;
        let (start, back) = match event.keystroke.key.as_str() {
            "up" => (pos.map_or(last, |i| i.saturating_sub(1)), true),
            "down" => (pos.map_or(0, |i| (i + 1).min(last)), false),
            "home" => (0, false),
            "end" => (last, true),
            "left" | "right" if self.route == Route::Proxy && self.ins.tree => {
                let Some(row) = self
                    .ins
                    .record
                    .as_deref()
                    .and_then(|r| hot_summary(r, false))
                else {
                    return;
                };
                let parents = self.ins.groups.parents(&row);
                if !parents.iter().any(|key| {
                    rows.iter().any(|r| {
                        r.record_type == "Group"
                            && r.id.strip_prefix("group-") == Some(key.as_str())
                    })
                }) {
                    return;
                }
                let key = if event.keystroke.key == "right" {
                    parents
                        .into_iter()
                        .find(|key| self.ins.groups.folded.contains_key(key))
                } else {
                    parents
                        .into_iter()
                        .take_while(|key| !self.ins.groups.folded.contains_key(key))
                        .last()
                };
                let Some(key) = key else {
                    return;
                };
                self.ins.groups.toggle(key);
                self.ins.reveal_selection = true;
                self.refresh(w, cx);
                cx.stop_propagation();
                return;
            }
            "enter" if pos.is_some() => {
                self.ins.show_details = true;
                cx.notify();
                return;
            }
            _ => return,
        };
        let Some(ix) = (0..rows.len())
            .map_while(|n| {
                if back {
                    start.checked_sub(n)
                } else {
                    Some(start + n)
                }
            })
            .find(|&i| rows.get(i).is_some_and(|r| r.record_type != "Group"))
        else {
            return;
        };
        let id = rows[ix].id.clone();
        if self.route == Route::Capture {
            self.ins.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        self.select(&id, w, cx);
        cx.stop_propagation();
    }

    fn sessions(&self, narrow: bool, cx: &mut Cx) -> AnyElement {
        if self.ins.rows.is_empty() {
            return Empty::new()
                .min_h_0()
                .p_3()
                .gap_2()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .when(self.route == Route::Capture || !narrow, |d| {
                    d.child(icon(Glyph::Inbox).size_5())
                })
                .child(
                    if self.query.read(cx).value().is_empty()
                        && (self.route == Route::Capture
                            || (!self.ins.filters.active() && !self.ins.filters.favorites_only))
                    {
                        if self.route == Route::Capture {
                            self.pages.capture.empty_hint(self, cx)
                        } else if self.transitioning() {
                            self.t("No sessions yet", "暂无会话")
                        } else if self.running.is_some() || self.status == "Running" {
                            self.t("Waiting for requests", "正在等待请求")
                        } else {
                            self.t(
                                "Start the proxy or import a HAR file",
                                "启动代理或导入 HAR 文件",
                            )
                        }
                    } else if self.route == Route::Proxy {
                        self.t("No matches · Adjust filters", "无匹配请求，请调整筛选条件")
                    } else {
                        self.t(
                            "No results · Adjust filters",
                            "暂无匹配流量，请调整筛选条件",
                        )
                    },
                )
                .into_any_element();
        }
        div()
            .id("traffic-list")
            .bg(cx.theme().colors.list)
            .when(self.route == Route::Proxy, |v| v.px(unit(6.)))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .track_focus(&self.list_focus)
            .focus_visible(|d| d.border_2().border_color(cx.theme().ring))
            .on_key_down(cx.listener(Self::list_keys))
            .child(
                uniform_list(
                    "sessions",
                    self.ins.rows.len(),
                    cx.processor(move |s, range: std::ops::Range<usize>, w, cx| {
                        // The title is centered inside the row. Clipping only its
                        // padding leaves the host legible, even below a pinned row.
                        let mut first = range.start;
                        if s.route == Route::Proxy && s.ins.tree {
                            let height = w.rem_size() * (session_height(w) / 16.);
                            let mut top = -s.ins.scroll.0.borrow().base_handle.offset().y;
                            if s.ins
                                .selected_ix
                                .is_some_and(|ix| height * (ix as f32) < top)
                            {
                                top += height;
                            }
                            let title_inset = (height - w.rem_size() * 1.25) * 0.5;
                            first = ((top - title_inset) / height).ceil() as usize;
                        }
                        let mut grouped = false;
                        range
                            .map(|ix| {
                                if s.ins.rows[ix].record_type == "Group"
                                    && s.ins.rows[ix].depth == 0
                                {
                                    grouped = ix >= first;
                                }
                                s.row(ix, narrow, grouped, w, cx)
                            })
                            .collect()
                    }),
                )
                .when_some(
                    self.ins.selected_ix.filter(|_| self.route == Route::Proxy),
                    |list, ix| {
                        list.with_decoration(PinnedSelection {
                            owner: cx.weak_entity(),
                            ix,
                        })
                    },
                )
                .track_scroll(&self.ins.scroll)
                .size_full(),
            )
            .into_any_element()
    }

    fn search(&self, cx: &App) -> Input {
        crate::ui::field(&self.query, 31., cx)
            .id("traffic-query")
            .small()
            .h_8()
            .prefix(icon(Glyph::Search))
            .aria_label(self.t("Filter traffic", "筛选流量"))
            .cleanable(true)
            .bg(cx.theme().sidebar)
    }

    fn clear_button(&self, cx: &Cx) -> Button {
        icon_button(
            "clear",
            Glyph::Trash,
            self.t("Clear sessions and packets…", "清空会话与数据包…"),
        )
        .when(self.route == Route::Proxy, |b| {
            b.custom(
                ButtonCustomVariant::new(cx)
                    .foreground(cx.theme().muted_foreground)
                    .hover_foreground(cx.theme().danger)
                    .hover(cx.theme().muted)
                    .active(ui::palette(cx).danger_surface),
            )
        })
        .track_focus(&self.menu_focus.clear)
        .disabled(self.clear_unavailable())
        .on_click(cx.listener(|s, _, w, cx| {
            w.focus(&s.menu_focus.clear, cx);
            s.clear_sessions(w, cx)
        }))
    }

    fn toggle_details(&self, details: bool, cx: &Cx) -> Button {
        icon_button(
            "toggle-details",
            if details {
                Glyph::ArrowLeft
            } else {
                Glyph::ArrowRight
            },
            if details {
                self.t("Back to sessions", "返回会话")
            } else {
                self.t("View details", "查看详情")
            },
        )
        .disabled(self.ins.selected.is_empty())
        .on_click(cx.listener(move |s, _, w, cx| {
            if s.route == Route::Proxy && w.viewport_size().width > w.rem_size() * 45. {
                // Both panes are visible. Move keyboard access to the current
                // request without selecting it again or resetting its draft.
                w.focus(&s.menu_focus.request, cx);
                return;
            }
            s.ins.show_details = !details;
            cx.notify()
        }))
    }

    pub(crate) fn single_packet_pane(w: &Window) -> bool {
        let rem = w.rem_size();
        w.viewport_size().width < rem * 52. || w.viewport_size().height < rem * 26.
    }
    pub(crate) fn packet_detail_only(&self, w: &Window) -> bool {
        Self::single_packet_pane(w)
            && self.ins.show_details
            && !self.ins.selected.is_empty()
            && self
                .ins
                .record
                .as_ref()
                .is_some_and(|r| matches!(r.as_ref(), TrafficRecord::Capture(_)))
    }

    fn packets(&self, w: &Window, cx: &mut Cx) -> AnyElement {
        let rem = w.rem_size();
        let compact = Self::single_packet_pane(w);
        let narrow = w.viewport_size().width < rem * 46.;
        let details = self.packet_detail_only(w);
        let expanded = !compact && self.ins.packet_expanded;
        let headings = packet_grid(
            [
                self.t("No.", "序号"),
                self.t("Time (UTC)", "时间 UTC"),
                self.t("Source", "源"),
                self.t("Destination", "目标"),
                self.t("Protocol", "协议"),
                self.t("Bytes", "长度"),
                self.t("Captured", "已捕获"),
            ]
            .map(str::to_owned),
            narrow,
            true,
            cx,
        );
        let search = |cx: &Cx| {
            h_flex()
                .gap_1()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(self.search(cx).when(compact, |input| input.h_6())),
                )
                .child(self.clear_button(cx))
        };
        let top = v_flex()
            .size_full()
            .bg(cx.theme().background)
            .when(compact, |d| {
                d.child(
                    h_flex()
                        .h_8()
                        .px_2()
                        .flex_shrink_0()
                        .when(!details, |v| v.child(search(cx).flex_1()))
                        .child(self.toggle_details(details, cx)),
                )
            })
            .when(!details, |d| {
                d.child(
                    h_flex()
                        .h_7()
                        .flex_shrink_0()
                        .px_3()
                        .bg(cx.theme().sidebar)
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(headings),
                )
                .child(self.sessions(narrow, cx))
            });
        if details {
            return self.details(w, cx);
        }
        let metrics = routes::capture::metrics(self, compact, cx);
        if compact {
            return v_flex()
                .size_full()
                .child(metrics)
                .child(top.flex_1().min_h_0())
                .into_any_element();
        }
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_shrink_0()
                    .pr_3()
                    .gap_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(metrics)
                    .child(search(cx).w(rems(17.))),
            )
            .child(
                div().flex_1().min_h_0().child(
                    gpui_kit::component::v_resizable("capture-workbench")
                        .child(
                            resizable_panel()
                                .visible(!expanded)
                                .size((w.viewport_size().height - rem * 9.5) * 0.58)
                                .size_range(rem * 6.0..Pixels::MAX)
                                .child(top),
                        )
                        .child(
                            resizable_panel()
                                .size_range(rem * 7.0..Pixels::MAX)
                                .child(self.details(w, cx)),
                        ),
                ),
            )
            .into_any_element()
    }

    pub(super) fn session_max_width(w: &Window) -> Pixels {
        let rem = w.rem_size();
        (w.viewport_size().width - rem * (3.375 + 22.)).max(rem * 19.)
    }

    pub(super) fn session_width(w: &Window) -> Pixels {
        let rem = w.rem_size();
        ((w.viewport_size().width - rem * 3.375) * 0.305)
            .round()
            .clamp(rem * (313. / 16.), rem * 24.5)
    }

    pub(super) fn session_preference(&self, w: &Window) -> Pixels {
        self.ins
            .sidebar_width
            .unwrap_or_else(|| Self::session_width(w))
            .clamp(w.rem_size() * 19., Self::session_max_width(w))
    }

    fn layout_switch(&self, w: &mut Window, cx: &mut Cx) -> Div {
        let mut tip = None;
        let group = h_flex()
            .id("session-layout")
            .bg(cx.theme().muted)
            .rounded(unit(7.))
            .p_0p5()
            .flex_shrink_0()
            .children(
                [
                    (
                        false,
                        "session-list",
                        Glyph::List,
                        self.t("List view", "列表视图"),
                    ),
                    (
                        true,
                        "session-tree",
                        Glyph::ListTree,
                        self.t("Tree view", "树状视图"),
                    ),
                ]
                .map(|(tree, id, glyph, label)| {
                    let selected = self.ins.tree == tree;
                    let focus = w
                        .use_keyed_state(id, cx, |_, cx| cx.focus_handle().tab_stop(true))
                        .read(cx)
                        .clone();
                    let help = format!("{label}  ⌘T");
                    if focus.is_focused(w) && w.last_input_was_keyboard() {
                        tip = Some(
                            gpui_kit::component::tooltip::Tooltip::new(help.clone()).build(w, cx),
                        );
                    }
                    Button::new(id)
                        .ghost()
                        .track_focus(&focus)
                        .toggled(selected)
                        .child(icon(glyph).size_4())
                        .h_7()
                        .w_8()
                        .p_0()
                        .rounded(cx.theme().radius)
                        .accessibility_label(label)
                        .tooltip(help)
                        .tooltip_show_delay(Duration::from_millis(420))
                        .selected(selected)
                        .when(selected, |b| {
                            b.bg(cx.theme().background)
                                .text_color(cx.theme().foreground)
                                .shadow_sm()
                        })
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if tree != s.ins.tree {
                                s.dispatch(DesktopCommand::ToggleTree, w, cx);
                            }
                        }))
                }),
            );
        div()
            .relative()
            .flex_shrink_0()
            .child(group)
            .when_some(tip, |row, tip| {
                row.child(deferred(div().absolute().left_0().top_6().child(tip)))
            })
    }

    pub(crate) fn workbench(&self, w: &mut Window, cx: &mut Cx) -> AnyElement {
        if self.route == Route::Capture {
            return self.packets(w, cx);
        }
        if let Some(panel) = self.network_panel(w, cx) {
            return panel;
        }
        let rem = w.rem_size();
        let compact = w.viewport_size().width <= rem * 45.;
        let details = compact && self.ins.show_details && !self.ins.selected.is_empty();
        let short = w.viewport_size().height < rem * 26.;
        let (_, download, tunnel) = self.proxy_totals();
        let totals = format!(
            "{} · ↓ {download} B",
            if tunnel {
                self.t("Includes tunnel traffic", "含设备隧道")
            } else {
                self.t("Local proxy", "本机代理")
            }
        );
        let matched = self.ins.matched;
        let total = self.ins.total;
        let filtered = self.ins.filters.active()
            || self.ins.filters.favorites_only
            || !self.query.read(cx).value().is_empty();
        let label = self.t("Sessions", "会话");
        let chinese = self.chinese;
        let totals = if matched > DISPLAY_LIMIT {
            format!(
                "{} {matched} / {total} · {} {DISPLAY_LIMIT} · {totals}",
                self.t("Matched", "匹配"),
                self.t("Shown", "显示")
            )
        } else if filtered {
            format!("{matched}/{total} · {totals}")
        } else {
            format!("{matched} · {totals}")
        };
        let count = h_flex()
            .id("record-count")
            .role(Role::Status)
            .aria_label(totals.clone())
            .min_w_0()
            .gap_1p5()
            .tooltip(move |w, cx| {
                gpui_kit::component::tooltip::Tooltip::new(totals.clone()).build(w, cx)
            });
        #[cfg(test)]
        let count = count.test_support();
        let locale = self.locale();
        let tree = self.ins.tree;
        let paths = self.ins.groups.paths;
        let oldest = self.ins.filters.oldest_first;

        let owner = cx.weak_entity();

        let more = icon_button(
            "sessions-more",
            Glyph::Ellipsis,
            self.t("Session actions", "会话操作"),
        );
        let more = ui::dropdown(more, &self.menu_focus.sessions, move |menu, _, _| {
            let command = |label: &'static str, action: DesktopCommand| {
                let owner = owner.clone();
                PopupMenuItem::new(label).on_click(move |_, w, cx| {
                    if let Some(owner) = owner.upgrade() {
                        owner.update(cx, |s, cx| {
                            if s.route == Route::Proxy {
                                s.dispatch(action, w, cx)
                            }
                        });
                    }
                })
            };
            menu.item(
                command(
                    locale.text("Group by host", "按主机分组"),
                    DesktopCommand::ToggleTree,
                )
                .checked(tree),
            )
            .item(
                PopupMenuItem::new(locale.text("Group by path", "按路径分层"))
                    .checked(paths && tree)
                    .on_click({
                        let owner = owner.clone();
                        move |_, w, cx| {
                            if let Some(owner) = owner.upgrade() {
                                owner.update(cx, |s, cx| {
                                    if s.route != Route::Proxy {
                                        return;
                                    }
                                    s.ins.groups.paths = !(tree && paths);
                                    s.ins.tree = true;
                                    s.reveal_after_switch();
                                    s.refresh(w, cx);
                                    cx.notify();
                                });
                            }
                        }
                    }),
            )
            .item(
                PopupMenuItem::new(locale.text("Oldest first", "最早优先"))
                    .checked(oldest)
                    .on_click({
                        let owner = owner.clone();
                        move |_, w, cx| {
                            if let Some(owner) = owner.upgrade() {
                                owner.update(cx, |s, cx| {
                                    if s.route != Route::Proxy {
                                        return;
                                    }
                                    s.ins.filters.oldest_first = !oldest;
                                    s.ins.reveal_selection = true;
                                    s.refresh(w, cx);
                                    cx.notify();
                                });
                            }
                        }
                    }),
            )
            .separator()
            .item(command(
                locale.text("Import HAR…", "导入 HAR…"),
                DesktopCommand::ImportHar,
            ))
            .item(command(
                locale.text("Export HAR…", "导出 HAR…"),
                DesktopCommand::ExportHar,
            ))
        });
        let switch = self.layout_switch(w, cx);
        let query = self.query_picker(w, cx);
        let summary = self.filter_summary(cx);
        let sessions = self.sessions(short, cx);
        let actions = h_flex()
            .flex_shrink_0()
            .child(self.toggle_details(details, cx))
            .child(self.device_picker(cx))
            .child(
                icon_button(
                    "favorites-only",
                    Glyph::Star,
                    self.t("Show only starred sessions", "仅显示已收藏会话"),
                )
                .toggled(self.ins.filters.favorites_only)
                .when(self.ins.filters.favorites_only, |b| {
                    b.text_color(cx.theme().warning)
                        .bg(ui::palette(cx).warning_surface)
                })
                .on_click(cx.listener(|s, _, w, cx| {
                    s.ins.filters.favorites_only = !s.ins.filters.favorites_only;
                    s.ins.reconcile_favorite =
                        s.ins.filters.favorites_only && s.ins.selected.is_empty();
                    s.ins.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    s.refresh(w, cx);
                    cx.notify();
                })),
            )
            .child(div().w_px().h_4().mx_1().bg(cx.theme().border))
            .child(self.clear_button(cx))
            .child(more);
        // Measure the actual panel each layout pass. The resize callback is
        // only delivered on release, and the window also includes the inspector.
        let left = container_query(move |size, _, cx| {
            let wide = size.width >= px(640.);
            let tight = size.width < rem * 26.;
            let digits = if filtered {
                format!("{matched} / {total}")
            } else {
                matched.to_string()
            };
            // Leave the input edge fixed as counts change. At the minimum
            // pane width a long ratio uses two baselines within the same row.
            let stacked = filtered
                && ((size.width < rem * 22. && digits.len() > 6)
                    || (digits.len() > 9 && (wide || size.width < rem * 28.)));
            let show_label = size.width >= rem * 26.
                || (size.width >= rem * 22. && (chinese || digits.len() <= 5));
            let count = count
                .when(wide, |v| v.w(unit(132.)).flex_shrink_0())
                .when(!wide, |v| v.flex_1())
                .when(show_label, |v| {
                    v.child(
                        div()
                            .flex_shrink_0()
                            .text_size(unit(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(label),
                    )
                })
                .child(
                    div()
                        .min_w_0()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_xs()
                        .line_height(unit(15.))
                        .when(!stacked, |d| d.truncate())
                        .child(if stacked {
                            format!("{matched} /\n{total}")
                        } else {
                            digits
                        }),
                );
            let first = h_flex()
                .gap(if tight { unit(4.) } else { unit(10.) })
                .child(switch)
                .child(count);
            let actions = actions.when(!tight, |v| v.gap_0p5());
            let controls = v_flex()
                .gap_2()
                .flex_shrink_0()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .px(if tight { unit(6.) } else { unit(12.) })
                .py(if short { unit(6.) } else { unit(8.) })
                .border_b_1()
                .border_color(cx.theme().border);
            let controls = if wide {
                controls.child(first.child(query.flex_1().min_w_0()).child(actions))
            } else {
                controls.child(first.child(actions)).child(query.w_full())
            };
            v_flex()
                .size_full()
                .bg(cx.theme().colors.list)
                .child(
                    controls
                        .children(summary)
                        .on_prepaint(Self::protect_toolbar),
                )
                .child(sessions)
        });
        if compact {
            if details {
                self.details(w, cx)
            } else {
                left.into_any_element()
            }
        } else {
            let detail = self.details(w, cx);
            // A Kit fixed panel remembers its first measurement. Reapply the
            // preferred width when the window or rem changes, but keep a drag
            // preference even if a smaller viewport temporarily clamps it.
            let preferred = self.session_preference(w);
            let split = w.use_keyed_state("session-split", cx, |_, _| {
                gpui_kit::component::ResizableState::default()
            });
            let last = w.use_keyed_state("session-preference", cx, |_, _| preferred);
            if *last.read(cx) != preferred && !split.read(cx).is_resizing() {
                split.update(cx, |state, _| state.clear());
                last.update(cx, |value, _| *value = preferred);
            }
            h_resizable("workbench")
                .with_state(&split)
                .on_resize(cx.listener(
                    |s, state: &Entity<gpui_kit::component::ResizableState>, _, cx| {
                        s.ins.sidebar_width = state.read(cx).sizes().first().copied();
                        cx.notify();
                    },
                ))
                .child(
                    resizable_panel()
                        .size(preferred)
                        .fixed()
                        // Re-clamp a fixed split after zoom or window resize. Leave
                        // room for both the navigation rail and the detail minimum.
                        .size_range(rem * 19.0..Self::session_max_width(w))
                        .child(left),
                )
                .child(
                    resizable_panel()
                        .size_range(rem * 22.0..Pixels::MAX)
                        .child(detail),
                )
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod authority_tests {
    use super::authority_parts;
    #[test]
    fn middle_elision_retains_target_suffix_and_port() {
        for host in [
            "localhost:8080",
            "localhost:9080",
            "[::1]:8443",
            "北京.example.test:443",
            "a",
            "long-server.eu.example.test",
        ] {
            let (p, s) = authority_parts(host);
            assert_eq!(format!("{p}{s}"), host);
            if let Some((_, port)) = host.rsplit_once(':') {
                assert!(s.ends_with(port));
            }
        }
    }
}
