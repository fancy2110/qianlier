use super::*;
use ui::{Glyph, icon, icon_button, unit};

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
        "DNS" => cx.theme().chart_5,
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
        .font_family(cx.theme().mono_font_family.clone())
        .text_size(unit(if header { 10.5 } else { 11.5 }));
    let widths = if narrow {
        [42., 119., 0., 0., 72., 58., 0.]
    } else {
        [52., 0., 0., 0., 104., 60., 0.]
    };
    for (ix, value) in values.into_iter().enumerate() {
        if narrow && matches!(ix, 2 | 3) {
            continue;
        }
        let width = widths[ix];
        let mut cell = div()
            .truncate()
            .min_w_0()
            .pr_2()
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
            w.push_notification(self.t("Session no longer in list", "会话已移出列表"), cx);
            return;
        }
        self.ins.filters.open = None;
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
            RowAction::CopyUrl => {
                if let Some(r) = self.ins.record.as_ref().and_then(|r| r.as_proxy()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(request_url(r)));
                    self.proxy_feedback(self.t("URL copied", "已复制 URL"), cx);
                }
            }
            RowAction::Curl => self.copy_curl(w, cx),
            RowAction::Replay => self.replay_selected(w, cx),
            RowAction::Tags | RowAction::Notes => {
                self.ins.show_details = true;
                self.ins.tab = if matches!(action, RowAction::Tags) {
                    6
                } else {
                    7
                };
                self.format(w, cx);
                cx.notify();
            }
        }
    }

    fn row(&self, ix: usize, narrow: bool, cx: &mut Cx) -> impl IntoElement + use<> {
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
            .when(selected, |d| d.bg(cx.theme().list_active))
            .when(!selected, |d| d.hover(|v| v.bg(cx.theme().list_hover)))
            .on_click(cx.listener(move |s, _, w, cx| {
                w.focus(&s.list_focus, cx);
                s.select(&id, w, cx);
            }));
        let url = r.url.as_deref().unwrap_or(&r.title);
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
                    r.title.clone(),
                ],
                narrow,
                false,
                cx,
            );
            row = row
                .h(unit(if narrow { 40. } else { 24. }))
                .border_b_1()
                .border_color(cx.theme().border.opacity(0.55))
                .aria_label(format!(
                    "{seq} {time} {} → {} {} {size} B",
                    raw.source, raw.destination, r.protocol
                ))
                .child(
                    div()
                        .w(unit(2.))
                        .h_full()
                        .when(selected, |v| v.bg(cx.theme().primary)),
                )
                .child(
                    v_flex()
                        .pl(unit(10.))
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
                .h(unit(if self.ins.tree { 29. } else { 50. }))
                .border_l_2()
                .border_color(if selected {
                    cx.theme().primary
                } else {
                    cx.theme().transparent
                })
                .pr_3()
                .pl_1()
                .font_family(cx.theme().mono_font_family.clone())
                .text_xs()
                .aria_label(format!(
                    "{method} {status} {url} · {}",
                    r.origin(self.locale())
                ));
            if r.record_type == "Group" {
                let closed = self
                    .ins
                    .groups
                    .contains(r.host.as_deref().unwrap_or_default());
                let group_id = r.id.clone();
                row = row
                    .tab_stop(true)
                    .aria_label(r.title.clone())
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
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(r.title.clone()),
                    );
            } else {
                let identity = h_flex()
                    .gap_1()
                    .text_size(unit(11.))
                    .text_color(cx.theme().muted_foreground)
                    .child(div().min_w_12().child(method.to_owned()))
                    .child(
                        div()
                            .w_6()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(status_color(r.status_code, cx))
                            .child(status),
                    )
                    .when(r.tunnel, |v| v.child(icon(Glyph::Smartphone).size_3()))
                    .when(r.graphql, |v| v.child("GraphQL"));
                let secure = r.protocol_label() == "HTTPS";
                let marked = self.ins.filters.favorites.contains(&r.id);
                row = row.child(
                    div()
                        .id(SharedString::from(format!("star-slot-{}", r.id)))
                        .w(unit(18.))
                        .flex_shrink_0()
                        .when(!marked, |v| {
                            v.opacity(0.)
                                .group_hover("proxy-row", |v| v.opacity(1.))
                                .in_focus(|v| v.opacity(1.))
                        })
                        .child(
                            self.favorite_button(format!("star-{}", r.id), r.id.clone(), cx)
                                .size(unit(17.))
                                .icon(icon(Glyph::Star).size_3()),
                        ),
                );
                let identity = identity
                    .when(r.replay_of.is_some(), |v| {
                        v.child(icon(Glyph::RotateCw).size_3())
                    })
                    .when(secure, |v| {
                        v.child(
                            icon(if r.inspection == Some(proxy::InspectionMode::HttpsMitm) {
                                Glyph::LockOpen
                            } else {
                                Glyph::Lock
                            })
                            .size_3(),
                        )
                    });
                if self.ins.tree {
                    row = row.gap_1().child(identity).child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(r.path.clone().unwrap_or_default()),
                    );
                } else {
                    let meta = r
                        .duration_ms
                        .map(|n| format!("{n} ms"))
                        .or_else(|| r.response_size.map(|n| format!("{n} B")));
                    let full_address = SharedString::from(url.to_owned());
                    row = row.child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                div()
                                    .truncate()
                                    .id(SharedString::from(format!("address-{}", r.id)))
                                    .tooltip(move |w, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(
                                            full_address.clone(),
                                        )
                                        .build(w, cx)
                                    })
                                    .font_weight(if selected {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .child(if url.starts_with('/') {
                                        format!("{}{url}", r.host.as_deref().unwrap_or_default())
                                    } else {
                                        without_http_scheme(url).to_owned()
                                    }),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .min_w_0()
                                    .child(identity)
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .flex_1()
                                            .text_size(unit(10.5))
                                            .text_color(cx.theme().muted_foreground)
                                            .children(
                                                r.app_label
                                                    .clone()
                                                    .or_else(|| r.device_name.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(unit(10.5))
                                            .text_color(cx.theme().muted_foreground)
                                            .flex_shrink_0()
                                            .children(meta),
                                    ),
                            ),
                    );
                }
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
            .map(commands::ssl_proxying::normalize_host)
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
        let pos = rows.iter().position(|r| r.id == self.ins.selected);
        let last = rows.len() - 1;
        let (start, back) = match event.keystroke.key.as_str() {
            "up" => (pos.map_or(last, |i| i.saturating_sub(1)), true),
            "down" => (pos.map_or(0, |i| (i + 1).min(last)), false),
            "home" => (0, false),
            "end" => (last, true),
            "left" | "right" if self.route == Route::Proxy && self.ins.tree => {
                let Some(host) = self
                    .ins
                    .record
                    .as_ref()
                    .and_then(|r| r.as_proxy())
                    .and_then(|r| r.request.host.as_ref())
                    .map(|h| h.to_lowercase())
                else {
                    return;
                };
                if event.keystroke.key == "right" {
                    self.ins.groups.remove(&host);
                } else if pos.is_some() {
                    self.ins.groups.insert(host);
                } else {
                    return;
                }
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
            return v_flex()
                .flex_1()
                .min_h_0()
                .justify_center()
                .items_center()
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
                        if self.route == Route::Proxy && self.running.is_some() {
                            self.t("Waiting for requests", "正在等待请求")
                        } else if self.route == Route::Proxy {
                            self.t("Start the proxy", "启动代理以查看请求")
                        } else {
                            self.t("Start to collect traffic", "点击开始以采集流量")
                        }
                    } else if self.route == Route::Proxy {
                        self.t("No matches", "暂无匹配请求")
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
            .flex_1()
            .min_h_0()
            .min_w_0()
            .track_focus(&self.list_focus)
            .focus_visible(|d| d.border_1().border_color(cx.theme().ring))
            .on_key_down(cx.listener(Self::list_keys))
            .child(
                uniform_list(
                    "sessions",
                    self.ins.rows.len(),
                    cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                        range.map(|ix| s.row(ix, narrow, cx)).collect()
                    }),
                )
                .track_scroll(&self.ins.scroll)
                .size_full(),
            )
            .into_any_element()
    }

    fn search(&self, cx: &App) -> Input {
        Input::new(&self.query)
            .id("traffic-query")
            .small()
            .h_7()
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
        .disabled(self.route == Route::Proxy && !self.ins.has_traffic)
        .on_click(cx.listener(|s, _, w, cx| s.clear_sessions(w, cx)))
    }

    fn toggle_details(&self, details: bool, cx: &Cx) -> Button {
        button(
            "toggle-details",
            if details {
                self.t("Back", "返回列表")
            } else {
                self.t("Details", "查看详情")
            },
        )
        .icon(icon(if details {
            Glyph::ArrowLeft
        } else {
            Glyph::ArrowRight
        }))
        .text_xs()
        .disabled(self.ins.selected.is_empty())
        .on_click(cx.listener(move |s, _, _, cx| {
            s.ins.show_details = !details;
            cx.notify()
        }))
    }

    fn packets(&self, w: &Window, cx: &mut Cx) -> AnyElement {
        let rem = w.rem_size();
        let compact = w.viewport_size().width < rem * 52. || w.viewport_size().height < rem * 26.;
        let narrow = w.viewport_size().width < rem * 46.;
        let details = compact && self.ins.show_details && !self.ins.selected.is_empty();
        let expanded = !compact && self.ins.packet_expanded;
        let headings = packet_grid(
            [
                self.t("No.", "序号"),
                self.t("Time (UTC)", "时间 UTC"),
                self.t("Source", "源"),
                self.t("Destination", "目标"),
                self.t("Protocol", "协议"),
                self.t("Bytes", "长度"),
                self.t("Info", "信息"),
            ]
            .map(str::to_owned),
            narrow,
            true,
            cx,
        );
        let search = |cx: &Cx| {
            h_flex()
                .gap_1()
                .child(div().flex_1().min_w_0().child(self.search(cx).h_6()))
                .child(self.clear_button(cx))
        };
        let top = v_flex()
            .size_full()
            .bg(cx.theme().sidebar)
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
                        .h(unit(31.))
                        .flex_shrink_0()
                        .px_3()
                        .bg(cx.theme().background)
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .relative()
                        .child(headings)
                        .when(!compact, |v| {
                            v.child(search(cx).absolute().right_2().w(unit(
                                if w.viewport_size().width < rem * 68. {
                                    100.
                                } else {
                                    172.
                                },
                            )))
                        }),
                )
                .child(self.sessions(narrow, cx))
            });
        if compact {
            return top
                .when(details, |d| {
                    d.child(div().flex_1().min_h_0().child(self.details(w, cx)))
                })
                .into_any_element();
        }
        gpui_kit::component::v_resizable("capture-workbench")
            .child(
                resizable_panel()
                    .visible(!expanded)
                    .size((w.viewport_size().height - rem * 10.6875) * 0.575)
                    .size_range(rem * 6.0..Pixels::MAX)
                    .child(top),
            )
            .child(
                resizable_panel().size_range(rem * 7.0..Pixels::MAX).child(
                    v_flex()
                        .size_full()
                        .when(!expanded, |p| p.pt(unit(5.)).bg(cx.theme().border))
                        .child(
                            div()
                                .size_full()
                                .min_h_0()
                                .bg(cx.theme().background)
                                .child(self.details(w, cx)),
                        ),
                ),
            )
            .into_any_element()
    }

    pub(crate) fn workbench(&self, w: &Window, cx: &mut Cx) -> AnyElement {
        if self.route == Route::Capture {
            return self.packets(w, cx);
        }
        let rem = w.rem_size();
        let compact = w.viewport_size().width < rem * 52.;
        let details = compact && self.ins.show_details && !self.ins.selected.is_empty();
        let port = self
            .running
            .and_then(|v| v.ports)
            .map(|p| p.0)
            .or(self.settings.http_port)
            .unwrap_or(8080);
        let short = w.viewport_size().height < rem * 26.;
        let drops = format!("{} {}", self.t("Dropped", "丢弃记录"), self.dropped);
        let status = self.service_label();
        let summary = match (self.feedback.as_ref(), self.running.and_then(|r| r.ports)) {
            (Some(message), _) if compact => message.clone(),
            (_, Some((http, _))) if compact => format!("HTTP {http}"),
            (_, None) if self.status == "Idle" && !compact => format!("127.0.0.1:{port}"),
            _ => status.clone(),
        };
        let bar = ui::toolbar(cx)
            .id("service-status")
            .role(Role::Status)
            .aria_label(format!("{status} · {drops}"))
            .h_10()
            .when(compact, |v| v.gap_1().px_2())
            .child(div().size(unit(7.)).flex_shrink_0().rounded_full().bg(
                if self.status.starts_with("Failed") {
                    cx.theme().danger
                } else if self.running.is_some() {
                    cx.theme().success
                } else {
                    cx.theme().muted_foreground
                },
            ))
            .child(
                div()
                    .id("proxy-listener")
                    .min_w_0()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child(summary)
                    .tooltip(move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(status.clone()).build(w, cx)
                    }),
            )
            .when(self.dropped > 0, |bar| {
                bar.child(div().text_color(cx.theme().warning).child(drops))
            })
            .child(div().flex_1())
            .when(!compact, |bar| {
                bar.when_some(self.feedback.as_ref(), |bar, message| {
                    bar.child(
                        div()
                            .id("proxy-feedback")
                            .role(Role::Status)
                            .text_color(cx.theme().info)
                            .child(message.clone()),
                    )
                })
            })
            .child(
                icon_button("import", Glyph::Upload, self.t("Import HAR…", "导入 HAR…"))
                    .on_click(cx.listener(|s, _, w, cx| s.har(true, w, cx))),
            )
            .child(
                icon_button(
                    "export",
                    Glyph::Download,
                    self.t("Export HAR…", "导出 HAR…"),
                )
                .on_click(cx.listener(|s, _, w, cx| s.har(false, w, cx))),
            )
            .child(div().w_px().h_5().bg(cx.theme().border))
            .child(self.system_switch(compact, cx))
            .child(self.run_button(cx));
        #[cfg(test)]
        let bar = bar.test_support();
        let (_, download, tunnel) = self.proxy_totals();
        let totals = format!(
            "{} · ↓ {download} B",
            if tunnel {
                self.t("Includes tunnel traffic", "含设备隧道")
            } else {
                self.t("Local proxy", "本机代理")
            }
        );
        let count = if self.ins.matched > DISPLAY_LIMIT {
            format!("{DISPLAY_LIMIT} / {}", self.ins.matched)
        } else {
            self.ins.matched.to_string()
        };
        let count = div()
            .id("record-count")
            .role(Role::Status)
            .aria_label(count.clone())
            .flex_shrink_0()
            .text_xs()
            .child(count)
            .tooltip(move |w, cx| {
                gpui_kit::component::tooltip::Tooltip::new(totals.clone()).build(w, cx)
            });
        #[cfg(test)]
        let count = count.test_support();
        let head = h_flex()
            .h_8()
            .px_3()
            .gap_1()
            .flex_shrink_0()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .when(
                self.chinese
                    || self.ins.sidebar_width.is_none_or(|size| size >= rem * 19.)
                    || compact,
                |h| {
                    h.child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .child(self.t("Sessions", "会话")),
                    )
                },
            )
            .child(count)
            .child(self.device_picker(cx))
            .child(div().flex_1())
            .when(compact, |h| h.child(self.toggle_details(details, cx)))
            .child(
                icon_button(
                    "tree",
                    Glyph::ListTree,
                    self.t("Group by host", "按主机分组"),
                )
                .toggled(self.ins.tree)
                .when(self.ins.tree, |b| {
                    b.bg(cx.theme().accent).text_color(cx.theme().info)
                })
                .on_click(cx.listener(|s, _, w, cx| s.toggle_tree(w, cx))),
            )
            .child(
                icon_button(
                    "favorites-only",
                    Glyph::Star,
                    self.t("Show only starred sessions", "仅显示已收藏会话"),
                )
                .toggled(self.ins.filters.favorites_only)
                .when(self.ins.filters.favorites_only, |b| {
                    b.text_color(cx.theme().warning)
                        .bg(cx.theme().warning.opacity(0.14))
                })
                .on_click(cx.listener(|s, _, w, cx| {
                    s.ins.filters.favorites_only = !s.ins.filters.favorites_only;
                    s.ins.reconcile_favorite = s.ins.filters.favorites_only;
                    s.ins.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    s.refresh(w, cx);
                    cx.notify();
                })),
            )
            .child(self.clear_button(cx));
        let left = v_flex()
            .size_full()
            .bg(cx.theme().background)
            .when(!details, |d| {
                d.child(head)
                    .child(
                        v_flex()
                            .px_3()
                            .pb_1()
                            .gap_1()
                            .flex_shrink_0()
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(div().min_w_0().flex_1().child(self.search(cx)))
                                    .child(self.filter_picker(short, cx)),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(self.quick_filters(cx))
                                    .child(div().flex_1())
                                    .children(self.active_filters(cx)),
                            ),
                    )
                    .child(self.sessions(short, cx))
            });
        let panel = if compact {
            if details {
                self.details(w, cx)
            } else {
                left.into_any_element()
            }
        } else {
            let detail = self.details(w, cx);
            h_resizable("workbench")
                .on_resize(cx.listener(
                    |s, state: &Entity<gpui_kit::component::ResizableState>, _, cx| {
                        s.ins.sidebar_width = state.read(cx).sizes().first().copied();
                        cx.notify();
                    },
                ))
                .child(
                    resizable_panel()
                        .size(rem * 20.5)
                        .fixed()
                        .size_range(rem * 17.0..rem * 36.)
                        .child(left),
                )
                .child(
                    resizable_panel().size_range(rem * 24.0..Pixels::MAX).child(
                        div()
                            .size_full()
                            .pl_px()
                            .bg(cx.theme().border)
                            .child(div().size_full().bg(cx.theme().background).child(detail)),
                    ),
                )
                .into_any_element()
        };
        v_flex()
            .size_full()
            .child(bar)
            .children(self.system_warning(cx))
            .child(div().flex_1().min_h_0().child(panel))
            .into_any_element()
    }
}
