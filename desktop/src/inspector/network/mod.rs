use super::*;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::checkbox::Checkbox;
use qianlier::service::diagnostics as diag;
mod stats;
mod table;
mod waterfall;
pub(super) use stats::{Options, Report};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Panel {
    #[default]
    Sessions,
    Stats,
    Dns,
    Load,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NetworkTool {
    Stats,
    Dns,
    Load,
}
impl NetworkTool {
    pub(crate) const ALL: [Self; 3] = [Self::Stats, Self::Dns, Self::Load];
    fn panel(self) -> Panel {
        match self {
            Self::Stats => Panel::Stats,
            Self::Dns => Panel::Dns,
            Self::Load => Panel::Load,
        }
    }
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Stats => "network-stats",
            Self::Dns => "network-dns",
            Self::Load => "network-load",
        }
    }
    pub(crate) fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Stats => ("API stats", "API 统计"),
            Self::Dns => ("DNS lookup", "DNS 查询"),
            Self::Load => ("Load test", "压测"),
        }
    }
}
#[derive(Default)]
pub(super) struct Tools {
    panel: Panel,
    options: Options,
    explain: bool,
    pub(super) report: Option<Report>,
    scroll: UniformListScrollHandle,
    field: Option<Entity<InputState>>,
    generation: u64,
    pending: bool,
    invalid: bool,
    stop_focus: Option<FocusHandle>,
    review_focus: Option<FocusHandle>,
    lookup: Option<diag::Lookup>,
    target: Option<diag::Target>,
    steps: bool,
    authorized: bool,
    run: Option<diag::Run>,
    progress: Option<diag::Report>,
    pub(super) decoded: Option<u64>,
}
impl Tools {
    #[cfg(test)]
    pub(super) fn invalid_lookup(&self) -> bool {
        self.invalid && !self.pending && self.lookup.is_none()
    }
    pub(super) fn reset(&mut self) {
        *self = Self {
            generation: self.generation.wrapping_add(1),
            ..Default::default()
        };
    }
    pub(super) fn showing_stats(&self) -> bool {
        self.panel == Panel::Stats
    }
    pub(super) fn analysis(&self, capture: bool) -> Option<Options> {
        (!capture && self.panel == Panel::Stats).then(|| self.options.clone())
    }
    fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.invalid = false;
        self.lookup = None;
        self.pending = false;
        self.target = None;
        self.authorized = false;
        self.progress = None;
    }
}

fn time(us: Option<u64>) -> String {
    match us {
        None => "—".into(),
        Some(0) => "<0.001".into(),
        Some(n) if n < 10_000 => format!("{:.3}", n as f64 / 1000.),
        Some(n) if n >= 1_000_000 => format!("{}", n / 1000),
        Some(n) => format!("{:.1}", n as f64 / 1000.),
    }
}
fn volume(n: Option<u64>) -> String {
    match n {
        Some(n) if n >= 1048576 => format!("{:.1} MiB", n as f64 / 1048576.),
        Some(n) if n >= 1024 => format!("{:.1} KiB", n as f64 / 1024.),
        Some(n) => format!("{n} B"),
        None => "—".into(),
    }
}
fn ratio(errors: usize, total: usize) -> String {
    if total == 0 {
        "—".into()
    } else {
        format!("{:.1}%", errors as f64 * 100. / total as f64)
    }
}
impl Workspace {
    pub(crate) fn has_load_report(&self, generation: u64) -> bool {
        let t = &self.ins.tools;
        t.panel == Panel::Load
            && t.generation == generation
            && t.progress.is_some()
            && t.run.is_none()
    }
    pub(crate) fn focus_load_report(&mut self, generation: u64, w: &mut Window, cx: &mut Cx) {
        if self.has_load_report(generation)
            && let Some(handle) = self.ins.tools.review_focus.clone()
        {
            self.show_notifications(false, w, cx);
            w.defer(cx, move |w, cx| w.focus(&handle, cx));
        }
    }
    pub(crate) fn in_network_tool(&self) -> bool {
        self.ins.tools.panel != Panel::Sessions
    }
    pub(crate) fn network_tool_active(&self, tool: NetworkTool) -> bool {
        self.route == Route::Proxy && self.ins.tools.panel == tool.panel()
    }
    pub(crate) fn toggle_network_tool(&mut self, tool: NetworkTool, w: &mut Window, cx: &mut Cx) {
        if self.route != Route::Proxy {
            self.navigate(Route::Proxy, w, cx);
        }
        if self.route != Route::Proxy {
            return;
        }
        let panel = if self.ins.tools.panel == tool.panel() {
            Panel::Sessions
        } else {
            tool.panel()
        };
        self.show_panel(panel, None, w, cx);
    }
    pub(crate) fn open_proxy(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.route == Route::Proxy && self.in_network_tool() {
            self.show_panel(Panel::Sessions, None, w, cx);
        } else {
            self.navigate(Route::Proxy, w, cx);
        }
    }

    pub(crate) fn network_search(&mut self, w: &mut Window, cx: &mut Cx) -> bool {
        if let Some(field) = self.ins.tools.field.as_ref() {
            w.focus(&field.focus_handle(cx), cx);
            return true;
        }
        false
    }

    fn show_panel(&mut self, panel: Panel, prefill: Option<String>, w: &mut Window, cx: &mut Cx) {
        self.dismiss_pickers();
        // Invalidate in-flight preview and clipboard work before hiding the
        // detail. Keep replay drafts and the selected record in their owner.
        if !self.in_network_tool() && self.ins.record.is_some() {
            self.ins.request += 1;
            self.ins.show_find = false;
        }
        let tools = &mut self.ins.tools;
        tools.invalidate();
        tools.run = None;
        tools.panel = panel;
        tools.steps = false;
        tools.review_focus = Some(cx.focus_handle().tab_stop(true));
        tools.stop_focus = Some(cx.focus_handle().tab_stop(true));
        tools.report = None;
        tools.field = None;
        if matches!(panel, Panel::Dns | Panel::Load) {
            let initial = prefill.unwrap_or_else(|| {
                if panel == Panel::Load {
                    "http://127.0.0.1:8081/".into()
                } else {
                    String::new()
                }
            });
            let field = cx.new(|cx| InputState::new(w, cx).default_value(initial));
            cx.subscribe_in(&field, w, |s, field, event, w, cx| {
                if s.ins.tools.field.as_ref() != Some(field) {
                    return;
                }
                match event {
                    InputEvent::Change => {
                        s.ins.tools.run = None;
                        s.ins.tools.invalidate();
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } if s.ins.tools.panel == Panel::Dns => {
                        s.run_lookup(w, cx)
                    }
                    _ => {}
                }
            })
            .detach();
            field.update(cx, |input, cx| input.focus(w, cx));
            tools.field = Some(field);
        }
        if panel == Panel::Sessions {
            self.format_at(w, cx, self.ins.navigation.current);
            w.focus(&self.list_focus, cx);
        }
        self.refresh(w, cx);
        cx.notify();
    }
    pub(in crate::inspector) fn network_panel(
        &self,
        w: &Window,
        cx: &mut Cx,
    ) -> Option<AnyElement> {
        let tools = &self.ins.tools;
        let body = match tools.panel {
            Panel::Sessions => return None,
            Panel::Stats => self.summary_table(w, cx),
            Panel::Dns => self.lookup_view(tools.field.as_ref()?, cx),
            Panel::Load => self.load_view(tools.field.as_ref()?, cx),
        };
        let back = ui::icon_button(
            "network-back",
            ui::Glyph::ArrowLeft,
            self.t("Back to sessions", "返回会话"),
        )
        .on_click(cx.listener(|s, _, w, cx| s.show_panel(Panel::Sessions, None, w, cx)));
        Some(
            v_flex()
                .size_full()
                .min_h_0()
                .min_w_0()
                .child(
                    ui::toolbar(cx)
                        .child(back)
                        .on_prepaint(Self::protect_toolbar),
                )
                .child(body)
                .into_any_element(),
        )
    }
    fn run_lookup(&mut self, w: &mut Window, cx: &mut Cx) {
        let t = &mut self.ins.tools;
        if t.pending {
            return;
        }
        let Some(input) = &t.field else { return };
        let host = input.read(cx).value().to_string();
        let focus = input.focus_handle(cx);
        t.invalidate();
        if !diag::valid_lookup_host(&host) {
            t.invalid = true;
            w.focus(&focus, cx);
            cx.notify();
            return;
        }
        t.pending = true;
        let generation = t.generation;
        self.run(
            w,
            cx,
            async move { Ok(diag::lookup(host).await) },
            move |s, lookup, _, cx| {
                if s.ins.tools.generation != generation || s.ins.tools.panel != Panel::Dns {
                    return;
                }
                cx.notify();
                s.ins.tools.lookup = Some(lookup);
                s.ins.tools.pending = false;
            },
        );
        cx.notify();
    }
    fn copy_result(&self, id: &'static str, value: String, cx: &Cx) -> Button {
        button(id, self.t("Copy", "复制"))
            .icon(ui::icon(ui::Glyph::Copy))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(value.clone()))
            }))
    }
    fn lookup_view(&self, input: &Entity<InputState>, cx: &Cx) -> AnyElement {
        let tools = &self.ins.tools;
        let label = self.t("Domain", "域名");
        let mut content=v_flex().gap_3().px_6().py_4()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(self.t("Live system lookup","实时系统解析")))
            .child(h_flex().gap_2().child(label)
                .child(div().flex_1().min_w_0().child(ui::field(input,32.,cx).id("dns-host").aria_label(label)))
                .on_prepaint(Self::protect_toolbar)
                .child(Button::new("dns-submit").primary().loading(tools.pending).disabled(tools.pending).label(match tools.lookup.as_ref().map(|l|&l.result){Some(Ok(_))=>self.t("Look up again","再次查询"),Some(Err(_))=>self.t("Retry","重试"),None=>self.t("Look up","查询")})
                    .on_click(cx.listener(|s,_,w,cx|s.run_lookup(w,cx)))))
            .when(tools.invalid,|v|{let warning=self.t("Enter one domain without spaces, a port or a URL.","请输入单个域名，不含空格、端口或 URL");v.child(div().id("dns-invalid").role(Role::Status).aria_label(warning).text_color(cx.theme().danger).child(warning))})
            .child(div().text_color(cx.theme().muted_foreground).child(self.t("IPv4 and IPv6 from the system resolver. Time includes scheduling and possible cache use. Packet time, cache hits and TTL are unavailable. Captures stay unchanged.","系统解析器返回 IPv4 和 IPv6。耗时包含调度，可能使用缓存。无法确认 DNS 报文耗时、缓存命中和 TTL。结果不会写入抓包。")));
        if let Some(result) = &tools.lookup {
            let elapsed = format!("{:.3} ms", result.elapsed.as_secs_f64() * 1000.);
            match &result.result {
                Ok(ips) if ips.is_empty() => {
                    content = content.child(format!(
                        "{} · {elapsed}",
                        self.t("No addresses returned", "未返回地址")
                    ))
                }
                Ok(ips) => {
                    let lines = ips
                        .iter()
                        .map(|ip| format!("{}    {ip}", if ip.is_ipv4() { "IPv4" } else { "IPv6" }))
                        .collect::<Vec<_>>();
                    content = content.child(
                        h_flex()
                            .gap_3()
                            .child(format!(
                                "{} · {} · {elapsed}",
                                input.read(cx).value(),
                                ips.len()
                            ))
                            .child(
                                self.copy_result(
                                    "dns-copy",
                                    ips.iter()
                                        .map(ToString::to_string)
                                        .collect::<Vec<_>>()
                                        .join("\n"),
                                    cx,
                                ),
                            ),
                    );
                    for line in lines {
                        content = content.child(
                            div()
                                .font_family(cx.theme().mono_font_family.clone())
                                .child(line),
                        );
                    }
                }
                Err(error) => {
                    let reason = match error {
                        diag::LookupError::Timeout => self.t("Lookup timed out", "解析超时"),
                        diag::LookupError::Failed(_) => self.t(
                            "Lookup failed. Check the domain and retry.",
                            "解析失败，请核对域名后重试。",
                        ),
                        diag::LookupError::Invalid => self.t("Invalid domain", "域名无效"),
                    };
                    content = content.child(
                        div()
                            .text_color(cx.theme().danger)
                            .child(format!("{reason} · {elapsed}")),
                    );
                }
            }
        }
        div()
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(content)
            .into_any_element()
    }
    fn start_load(&mut self, w: &mut Window, cx: &mut Cx) {
        let t = &mut self.ins.tools;
        if !t.authorized || t.run.is_some() {
            return;
        }
        let Some(target) = t.target.take() else {
            return;
        };
        let (run, mut rx) = diag::start(&self.runtime, target, t.steps);
        if let Some(handle) = t.stop_focus.clone() {
            w.defer(cx, move |w, cx| w.focus(&handle, cx));
        }
        t.generation = t.generation.wrapping_add(1);
        t.run = Some(run);
        t.authorized = false;
        t.progress = Some(Default::default());
        let generation = t.generation;
        cx.spawn_in(w, async move |this, cx| {
            while rx.changed().await.is_ok() {
                let report = rx.borrow_and_update().clone();
                let done = report.state != diag::State::Running;
                let result = this.update_in(cx, |s, w, cx| {
                    let t = &mut s.ins.tools;
                    if t.generation != generation {
                        return;
                    }
                    if done {
                        if t.stop_focus.as_ref().is_some_and(|f| f.is_focused(w))
                            && let Some(handle) = t.review_focus.clone()
                        {
                            w.defer(cx, move |w, cx| w.focus(&handle, cx));
                        }
                        t.run = None;
                    }
                    let error = matches!(
                        report.state,
                        diag::State::Error | diag::State::Protected | diag::State::Deadline
                    );
                    t.progress = Some(report);
                    if error {
                        s.record_issue(
                            Issue::localized(
                                Fault::Event,
                                "Load test stopped. Review the current report.",
                                "压测已停止，请查看本次报告。",
                            )
                            .for_load(generation),
                            true,
                            w,
                            cx,
                        );
                    }
                    cx.notify();
                });
                if result.is_err() || done {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }
    fn load_view(&self, input: &Entity<InputState>, cx: &Cx) -> AnyElement {
        let t = &self.ins.tools;
        let busy = t.run.is_some();
        let label = self.t("Test URL", "测试地址");
        let mut content=v_flex().px_6().py_4().gap_3()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(self.t("Single-target HTTP/1 GET test","单目标 HTTP/1 GET 压测")))
            .child(self.t("Use an authorized, read-only endpoint on loopback or a private IP. No query, credentials, redirects or proxy. Results stay out of sessions.","仅限自有或已授权的回环或私网 IP 只读接口。不带查询参数、凭据，不跟随重定向，不经过代理，不写入会话。"))
            .child(h_flex().gap_2().on_prepaint(Self::protect_toolbar).child(label).child(div().flex_1().min_w_0().child(ui::field(input,32.,cx).id("load-url").aria_label(label).disabled(busy))))
            .child(Checkbox::new("load-steps").checked(t.steps).disabled(busy).label(self.t("Step up from 1 to 2 to 4 requests/s","分级负载，每秒 1 → 2 → 4 次")).on_click(cx.listener(|s,v,_,cx|{
                if s.ins.tools.run.is_some() { return; }
                s.ins.tools.steps = *v;
                s.ins.tools.invalidate();
                cx.notify();
            })))
            .child(if t.steps {self.t("Concurrency ≤ 1 / 2 / 4 · 4 + 8 + 16 requests","并发上限 1 / 2 / 4 · 4 + 8 + 16 次")}else{self.t("Concurrency 1 · 1 request/s · 4 requests","并发 1 · 每秒 1 次 · 共 4 次")})
            .child(div().text_color(cx.theme().muted_foreground).child(self.t("30 s total · 3 s/request · 2 MiB/response. Stops at ≥ ⅓ errors after 3 completions per level. Non-2xx, timeouts and oversized responses count as errors.","总时限 30 秒，单次 3 秒，响应上限 2 MiB。每级完成至少 3 次后，错误率达到 ⅓ 自动停止。非 2xx、超时或响应超限均计为错误。")));
        if busy {
            content = content.child(
                h_flex()
                    .child(
                        Button::new("load-stop")
                            .when_some(t.stop_focus.as_ref(), |v, h| v.track_focus(h))
                            .danger()
                            .label(self.t("Stop", "立即停止"))
                            .on_click(cx.listener(|s, _, _, _| {
                                if let Some(run) = &s.ins.tools.run {
                                    run.stop();
                                }
                            })),
                    )
                    .child(self.t(
                        " Leaving this view also stops the run.",
                        " 离开本页也会停止。",
                    )),
            );
        } else if let Some(target) = &t.target {
            content = content
                .child(
                    div()
                        .font_family(cx.theme().mono_font_family.clone())
                        .child(format!("GET  {}", target.address())),
                )
                .child(
                    Checkbox::new("load-authorized")
                        .checked(t.authorized)
                        .label(self.t(
                            "I own this endpoint or have permission to load test it.",
                            "我拥有该接口或已获明确压测授权。",
                        ))
                        .on_click(cx.listener(|s, v, _, cx| {
                            s.ins.tools.authorized = *v;
                            cx.notify();
                        })),
                )
                .child(
                    h_flex().child(
                        Button::new("load-start")
                            .primary()
                            .disabled(!t.authorized)
                            .label(self.t("Start test", "确认开始"))
                            .on_click(cx.listener(|s, _, w, cx| s.start_load(w, cx))),
                    ),
                );
        } else {
            content=content.child(h_flex().child(Button::new("load-review").when_some(t.review_focus.as_ref(),|v,h|v.track_focus(h)).outline().label(self.t("Review target…","核对目标…")).on_click(cx.listener(|s,_,w,cx|{
                if let Some(input)=&s.ins.tools.field{
                    let target=diag::Target::parse(&input.read(cx).value());
                    if target.is_none(){s.publish(Issue::localized(Fault::Event,"Enter a loopback or private IP URL without credentials or query.","请输入不含凭据或参数的回环或私网 IP 网址。"),w,cx);}
                    s.ins.tools.target=target;cx.notify();
                }
            }))));
        }
        if let Some(report) = &t.progress {
            use diag::State::*;
            let state = match report.state {
                Running => self.t("Running", "进行中"),
                Stopped => self.t("Stopped manually", "手动停止"),
                Done => self.t("Completed", "已完成"),
                Protected => self.t("Error limit reached", "错误达到上限"),
                Deadline => self.t("Time limit reached", "达到时限"),
                Error => self.t("Test failed", "压测失败"),
            };
            let completed = report.levels.iter().map(|r| r.completed).sum::<usize>();
            let budget = if t.steps { 28 } else { 4 };
            let color = match report.state {
                Protected | Deadline | Error => cx.theme().danger,
                _ => cx.theme().primary,
            };
            content = content
                .child(
                    h_flex()
                        .justify_between()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(state)
                        .child(format!(
                            "{} {completed} / {} {budget}",
                            self.t("Completed", "已完成"),
                            self.t("Planned", "计划")
                        )),
                )
                .child(
                    div()
                        .h_2()
                        .rounded_sm()
                        .overflow_hidden()
                        .bg(cx.theme().muted)
                        .child(
                            div()
                                .h_full()
                                .bg(color)
                                .w(relative(completed as f32 / budget as f32)),
                        ),
                )
                .child(
                    table::columns(
                        [
                            self.t("Load/s", "目标/秒").into(),
                            self.t("Done/start", "完成/启动").into(),
                            self.t("Done/s", "完成/秒").into(),
                            "P50".into(),
                            "P95".into(),
                            "P99".into(),
                            self.t("Errors", "错误率").into(),
                            self.t("Timeouts", "超时").into(),
                        ],
                        4,
                        cx,
                    )
                    .text_color(cx.theme().muted_foreground),
                );
            for row in &report.levels {
                let p = |v| time(stats::percentile(&row.latency_us, v));
                let throughput = if row.elapsed < Duration::from_secs(1) {
                    "—".to_string()
                } else {
                    format!("{:.2}", row.completed as f64 / row.elapsed.as_secs_f64())
                };
                content = content.child(table::columns(
                    [
                        row.rate.to_string(),
                        format!("{}/{}", row.completed, row.started),
                        throughput,
                        p(50),
                        p(95),
                        p(99),
                        ratio(row.errors, row.completed),
                        row.timeouts.to_string(),
                    ],
                    4,
                    cx,
                ));
            }
            if report.levels.iter().any(|r| r.latency_us.is_empty()) {
                content = content.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(self.t(
                            "No successful samples in a level means no percentiles (—).",
                            "无成功样本的级别无法计算分位值（—）。",
                        )),
                );
            }
            let sizes = report
                .levels
                .iter()
                .map(|r| format!("{} / {}", r.latency_us.len(), r.completed))
                .collect::<Vec<_>>()
                .join("    ·    ");
            content = content.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "{}    {sizes}",
                        self.t(
                            "Percentiles in ms · successful / completed per level",
                            "分位数单位毫秒 · 每级成功样本 / 完成数"
                        )
                    )),
            );
        }
        if let Some(report) = &t.progress
            && report.state == diag::State::Done
            && report.levels.len() > 1
        {
            let first = &report.levels[0];
            let last = &report.levels[report.levels.len() - 1];
            if let (Some(a), Some(b)) = (
                stats::percentile(&first.latency_us, 95),
                stats::percentile(&last.latency_us, 95),
            ) {
                content=content.child(div().text_color(cx.theme().muted_foreground).child(format!("P95   {} → {} ms  ·  {}",time(Some(a)),time(Some(b)),self.t("Small samples include client and network time. Check server metrics before attributing a cause.","小样本含客户端和网络耗时，请对照服务端指标判断原因。"))));
            }
        }
        div()
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(content)
            .into_any_element()
    }
}
