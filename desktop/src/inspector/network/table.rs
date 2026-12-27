use super::*;
use gpui_kit::component::menu::DropdownMenu;
use stats::{Bucket, DIMENSIONS, Group, PERIODS, PHASES, SORT};

fn name(labels: &[(&'static str, &'static str)], ix: usize, locale: Locale) -> &'static str {
    let (en, zh) = labels[ix];
    locale.text(en, zh)
}
pub(super) fn columns(values: [String; 8], highlight: usize, cx: &App) -> Div {
    let mut row = h_flex().gap_1().w_full().text_xs();
    for (i, value) in values.into_iter().enumerate() {
        let value_is_p95 = i == highlight;
        row = row.child(
            div()
                .flex_1()
                .min_w_0()
                .text_right()
                .truncate()
                .when(value_is_p95, |d| {
                    d.font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().info)
                })
                .child(value),
        );
    }
    row
}
fn metrics(b: &Bucket, cx: &App) -> Div {
    columns(
        [
            format!("{}/{}", b.values.len(), b.count),
            time(b.mean),
            time(b.p(50)),
            time(b.p(95)),
            time(b.p(99)),
            ratio(b.failed, b.outcomes),
            volume((b.up_n > 0).then_some(b.upload)),
            volume((b.down_n > 0).then_some(b.download)),
        ],
        3,
        cx,
    )
}
impl Workspace {
    fn recompute(&mut self, w: &Window, cx: &mut Cx) {
        self.ins.tools.scroll = Default::default();
        self.ins.tools.report = None;
        self.refresh(w, cx);
        cx.notify();
    }
    fn choice(
        &self,
        id: &'static str,
        title: &'static str,
        labels: &'static [(&'static str, &'static str)],
        active: usize,
        set: fn(&mut Options, usize),
        cx: &Cx,
    ) -> AnyElement {
        let owner = cx.weak_entity();
        let locale = self.locale();
        Button::new(id)
            .small()
            .outline()
            .label(format!("{title}  {} ▾", name(labels, active, locale)))
            .dropdown_menu(move |mut menu, _, _| {
                for i in 0..labels.len() {
                    let owner = owner.clone();
                    menu = menu.item(
                        PopupMenuItem::new(name(labels, i, locale))
                            .checked(i == active)
                            .on_click(move |_, w, cx| {
                                if let Some(view) = owner.upgrade() {
                                    view.update(cx, |s, cx| {
                                        set(&mut s.ins.tools.options, i);
                                        s.recompute(w, cx);
                                    });
                                }
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }
    pub(super) fn summary_table(&self, _: &Window, cx: &Cx) -> AnyElement {
        let tools = &self.ins.tools;
        let opt = &tools.options;
        let controls = h_flex()
            .gap_2()
            .flex_wrap()
            .child(self.choice(
                "stats-group",
                self.t("Group", "分组"),
                &DIMENSIONS,
                opt.dimension,
                |o, i| o.dimension = i,
                cx,
            ))
            .child(self.choice(
                "stats-phase",
                self.t("Stage", "阶段"),
                &PHASES,
                opt.phase,
                |o, i| o.phase = i,
                cx,
            ))
            .child(self.choice(
                "stats-period",
                self.t("Window", "时段"),
                &PERIODS,
                opt.period,
                |o, i| o.period = i,
                cx,
            ))
            .child(self.choice(
                "stats-sort",
                self.t("Sort", "排序"),
                &SORT,
                opt.sort,
                |o, i| o.sort = i,
                cx,
            ))
            .child(
                button(
                    "stats-order",
                    if opt.ascending {
                        self.t("↑ Asc", "↑ 升序")
                    } else {
                        self.t("↓ Desc", "↓ 降序")
                    },
                )
                .on_click(cx.listener(|s, _, w, cx| {
                    let o = &mut s.ins.tools.options;
                    o.ascending = !o.ascending;
                    s.recompute(w, cx);
                })),
            );
        let mut header = v_flex()
            .bg(cx.theme().colors.list)
            .border_b_1()
            .border_color(cx.theme().border)
            .on_prepaint(Self::protect_toolbar)
            .px_3()
            .py_2()
            .gap_2()
            .text_xs()
            .flex_shrink_0()
            .child(controls);
        let mut filter = h_flex()
            .gap_2()
            .child(self.t("Session filters", "会话筛选"))
            .child(
                div().w_48().child(
                    ui::field(&self.query, 28., cx)
                        .small()
                        .id("stats-search")
                        .aria_label(self.t("Filter sessions", "筛选会话")),
                ),
            );
        if !opt.filters.is_empty() {
            let text = opt
                .filters
                .iter()
                .map(|(i, k)| format!("{} = {k}", name(&DIMENSIONS, *i, self.locale())))
                .collect::<Vec<_>>()
                .join(" · ");
            filter = filter.child(div().flex_1().truncate().child(text)).child(
                button("stats-undo", self.t("Remove filter", "撤销筛选")).on_click(cx.listener(
                    |s, _, w, cx| {
                        s.ins.tools.options.filters.pop();
                        s.recompute(w, cx);
                    },
                )),
            );
        } else {
            filter = filter.child(format!(
                "{} / {}  ·  {}",
                self.ins.matched,
                self.ins.total,
                self.t(
                    "Before list limit · API keys omit queries",
                    "列表截断前 · API 不含查询参数"
                )
            ));
        }
        header = header.child(
            filter.child(div().flex_1()).child(
                Button::new("stats-help")
                    .small()
                    .ghost()
                    .aria_expanded(tools.explain)
                    .label(if tools.explain {
                        self.t("Hide definitions", "收起统计说明")
                    } else {
                        self.t("Definitions", "统计说明")
                    })
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.ins.tools.explain = !s.ins.tools.explain;
                        cx.notify();
                    })),
            ),
        );
        let Some(report) = tools
            .report
            .as_ref()
            .filter(|report| report.options == *opt)
        else {
            return header
                .child(self.t("Calculating…", "计算中…"))
                .into_any_element();
        };
        let stamp = |v: u64| {
            let Ok(date) = ::time::Timestamp::from_milliseconds(v as i64) else {
                return "—".to_owned();
            };
            let date = date.to_utc();
            format!(
                "{} {:02}:{:02}:{:02}",
                date.date(),
                date.hour(),
                date.minute(),
                date.second()
            )
        };
        let scope = format!(
            "{}  {} – {} UTC  ·  {} {}  ·  {} {}  ·  {} {}  ·  {} {}",
            self.t("Matched", "匹配时段"),
            stamp(report.start),
            stamp(report.end),
            self.t("Current", "当前"),
            report.count,
            self.t("Previous", "前期"),
            report.previous,
            self.t("Excluded", "排除"),
            report.excluded,
            self.t("Groups", "分组"),
            report.rows.len()
        );
        header=header.child(div().text_color(cx.theme().muted_foreground).child(scope))
            .when(tools.explain, |v|v.child(div().text_color(cx.theme().muted_foreground).child(self.t("ms · nearest rank · failures = HTTP ≥400 or transport error / known outcomes · bytes = measured body only · excludes pending streams and WS frames","毫秒 · 最近秩分位数 · 失败为 HTTP ≥400 或传输错误，分母为已知结果 · 仅计实测正文 · 排除传输中和 WS 帧"))))
            .child(columns([self.t("Stage n / total","阶段有效 / 总数").into(),self.t("Mean ms","均值 ms").into(),"P50".into(),"P95".into(),"P99".into(),self.t("Group failure","整组失败率").into(),self.t("↑ Body","↑ 上传").into(),self.t("↓ Body","↓ 下载").into()],3,cx))
            .border_b_1().border_color(cx.theme().border);
        let mut panel = v_flex().flex_1().w_full().min_h_0().child(header);
        if report.rows.is_empty() {
            panel = panel.child(div().p_4().child(self.t(
                "No matching sessions. Adjust filters or capture requests.",
                "未找到匹配会话，请调整筛选或采集请求。",
            )));
        } else {
            let rows = uniform_list(
                "stats-rows",
                report.rows.len(),
                cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                    let Some(report) = &s.ins.tools.report else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|i| report.rows.get(i))
                        .map(|g| s.summary_row(g, cx))
                        .collect()
                }),
            )
            .track_scroll(&tools.scroll)
            .size_full();
            panel = panel.child(div().flex_1().w_full().min_h_0().child(rows));
        }
        panel.into_any_element()
    }

    fn summary_row(&self, g: &Group, cx: &Cx) -> Div {
        let o = &self.ins.tools.options;
        let b = &g.current;
        let key = g.key.clone();
        let dim = o.dimension;
        let slow = b.slow.clone();
        let label = slow.as_ref().map_or_else(
            || "—".into(),
            |(_, v)| format!("{}  {} ms", self.t("Slowest", "最慢"), time(Some(*v))),
        );
        let title = h_flex()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(key.clone()),
            )
            .child(
                Button::new(SharedString::from(format!("drill-{dim}-{key}")))
                    .ghost()
                    .small()
                    .label(self.t("Filter", "筛选"))
                    .tooltip(key.clone())
                    .disabled(o.filters.iter().any(|(d, _)| *d == dim))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let o = &mut s.ins.tools.options;
                        o.filters.push((dim, key.clone()));
                        o.dimension = if dim == 0 { 4 } else { 0 };
                        s.recompute(w, cx);
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("slow-{dim}-{}", g.key)))
                    .outline()
                    .small()
                    .label(label)
                    .disabled(slow.is_none())
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some((id, _)) = &slow {
                            s.ins.tools.previous = true;
                            s.show_panel(Panel::Sessions, None, w, cx);
                            s.select_detail(id.clone(), w, cx);
                            s.ins.show_details = true;
                            s.select_detail_tab(3, w, cx);
                        }
                    })),
            );
        let mut evidence = vec![format!(
            "{} {}/{}   ↑ n={}  ↓ n={}",
            self.t("Errors", "失败"),
            b.failed,
            b.outcomes,
            b.up_n,
            b.down_n
        )];
        if let Some((phase, mean, n)) = g.dominant {
            evidence.push(format!(
                "{} {} {} ms (n={n})",
                self.t("All stages · highest mean", "全阶段诊断 · 最高均值"),
                name(&PHASES, phase, self.locale()),
                time(Some(mean))
            ));
        }
        if b.legacy > 0 {
            evidence.push(format!(
                "{} {}",
                self.t("Legacy totals", "旧记录"),
                b.legacy
            ));
        }
        let mut hints = Vec::new();
        if dim == 0 && b.count > 1 {
            hints.push(
                self.t(
                    "Repeated path · check parameters before deduplication",
                    "路径重复，合并前核对参数",
                )
                .to_string(),
            );
        }
        for (count, en, zh) in [
            (b.revalidated, "Conditional 304", "条件请求 304"),
            (
                b.compress,
                "Plain text ≥16 KiB · check compression",
                "未压缩文本 ≥16 KiB，检查压缩",
            ),
            (b.large, "≥1 MiB · check pagination", "≥1 MiB，检查分页"),
            (b.encoded, "Content-encoded", "已编码"),
            (b.truncated, "Truncated", "正文截断"),
            (b.missing, "Missing body", "缺正文"),
        ] {
            if count > 0 {
                hints.push(format!("{} ×{count}", self.t(en, zh)));
            }
        }
        let muted = cx.theme().muted_foreground;
        let mut row = v_flex()
            .w_full()
            .min_w_0()
            .px_3()
            .py_2()
            .gap_1()
            .text_xs()
            .border_b_1()
            .border_color(cx.theme().table_row_border)
            .hover(|d| d.bg(cx.theme().list_hover))
            .child(title)
            .child(metrics(b, cx))
            .child(
                div()
                    .truncate()
                    .text_color(muted)
                    .child(evidence.join("    ·    ")),
            );
        if o.period != 0 {
            let empty = Bucket::default();
            let p = g.previous.as_deref().unwrap_or(&empty);
            row = row.child(div().truncate().text_color(muted).child(if p.count == 0 {
                self.t("No previous samples", "上期无样本").to_owned()
            } else {
                format!(
                    "{}  n={}/{}   P95 {} ms   ↑ {}   ↓ {}   {} {}",
                    self.t("Previous equal window", "前一等长时段"),
                    p.values.len(),
                    p.count,
                    time(p.p(95)),
                    volume((p.up_n > 0).then_some(p.upload)),
                    volume((p.down_n > 0).then_some(p.download)),
                    self.t("Failure", "失败率"),
                    ratio(p.failed, p.outcomes)
                )
            }));
        }
        let detail = hints.join("    ·    ");
        row.child(
            div()
                .id(SharedString::from(format!("evidence-{dim}-{}", g.key)))
                .truncate()
                .text_color(muted)
                .child(if detail.is_empty() {
                    " ".into()
                } else {
                    detail.clone()
                })
                .tooltip(move |w, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(detail.clone()).build(w, cx)
                }),
        )
    }
}
