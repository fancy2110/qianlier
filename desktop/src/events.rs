use super::*;
use gpui_kit::base::ElementExt as _;
use proxy::breakpoint::{BreakpointDecision, BreakpointHit, BreakpointPhase};
use qianlier::{
    service::{BreakpointEvent, Service, ServiceStatus},
    settings::NetworkMode,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Running {
    pub(super) mode: NetworkMode,
    pub(super) ports: Option<(u16, u16)>,
}
impl Running {
    fn snapshot(service: &Service) -> Option<Self> {
        (service.status() == &ServiceStatus::Running).then(|| Self {
            mode: service.mode(),
            ports: service.running_proxy_ports(),
        })
    }
}
use std::{collections::VecDeque, time::Instant};

const CAPACITY: usize = 64;
const TIMEOUT: Duration = Duration::from_secs(60);

fn live(event: &BreakpointEvent) -> bool {
    event.relay.strong_count() > 0 && event.published.elapsed() < TIMEOUT
}

fn read_only_response(hit: &BreakpointHit) -> bool {
    hit.phase == BreakpointPhase::Response && hit.message.body.is_none()
}

#[derive(Debug, Clone, Copy)]
enum Action {
    Forward,
    Replace,
    Abort,
}

pub struct Pending {
    queue: VecDeque<BreakpointEvent>,
    recent: VecDeque<(Instant, String)>,
    message: Entity<TextareaState>,
    validating: bool,
    invalid_json: Option<(usize, usize)>,
    collapsed: bool,
    confirming_abort: bool,
    cancel_focus: FocusHandle,
    abort_focus: FocusHandle,
    script: Option<proxy::request_script::RequestScript>,
    script_trigger: FocusHandle,
    script_cancel: FocusHandle,
    pub(super) last_timeout: Option<Instant>,
}

impl Pending {
    pub fn new(w: &mut Window, cx: &mut Cx) -> Self {
        Self {
            queue: VecDeque::new(),
            validating: false,
            invalid_json: None,
            collapsed: false,
            confirming_abort: false,
            cancel_focus: cx.focus_handle().tab_stop(true),
            abort_focus: cx.focus_handle().tab_stop(true),
            script: None,
            script_trigger: cx.focus_handle().tab_stop(true),
            script_cancel: cx.focus_handle().tab_stop(true),
            last_timeout: None,
            recent: VecDeque::new(),
            message: cx.new(|cx| TextareaState::new(w, cx)),
        }
    }

    fn cancel_abort(&mut self, w: &mut Window, cx: &mut Cx) {
        self.confirming_abort = false;
        w.focus(&self.abort_focus, cx);
        cx.notify();
    }

    fn sync(&mut self, w: &mut Window, cx: &mut Cx) {
        let text = self
            .queue
            .front()
            .map(|event| {
                serde_json::to_string_pretty(&event.hit.message).unwrap_or_else(|e| e.to_string())
            })
            .unwrap_or_default();
        self.validating = false;
        self.invalid_json = None;
        self.collapsed = false;
        self.confirming_abort = false;
        self.script = None;
        // A new head must never inherit another hit's draft or undo history.
        self.message = cx.new(|cx| TextareaState::new(w, cx).default_value(text));
        cx.notify()
    }

    fn prune(&mut self, w: &mut Window, cx: &mut Cx) {
        self.recent.retain(|(at, _)| at.elapsed() < TIMEOUT);
        let expired = self.queue.front().is_some_and(|front| !live(front));
        let count = self.queue.len();
        self.queue.retain(live);
        if expired {
            self.sync(w, cx);
        } else if count != self.queue.len() {
            cx.notify()
        }
    }

    fn take(
        &mut self,
        expected: (&str, BreakpointPhase),
        action: Action,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Option<BreakpointDecision> {
        self.prune(w, cx);
        let hit = &self.queue.front()?.hit;
        if self.validating
            || (hit.id.as_str(), hit.phase) != expected
            || (matches!(action, Action::Replace) && read_only_response(hit))
        {
            return None;
        }
        let decision = match action {
            Action::Forward => BreakpointDecision::Forward,
            Action::Abort => BreakpointDecision::Abort,
            Action::Replace => match serde_json::from_str(&self.message.read(cx).value()) {
                Ok(message) => BreakpointDecision::ReplaceAndForward { message },
                Err(e) => {
                    self.invalid_json = Some((e.line(), e.column()));
                    cx.notify();
                    return None;
                }
            },
        };
        self.invalid_json = None;
        if hit.phase == BreakpointPhase::Response && matches!(action, Action::Replace) {
            // Validation can reject a response edit while the original waiter stays live.
            self.validating = true;
            cx.notify();
        } else {
            self.queue.pop_front();
            self.sync(w, cx);
        }
        Some(decision)
    }

    fn validated(&mut self, id: &str, accepted: bool, w: &mut Window, cx: &mut Cx) {
        self.prune(w, cx);
        if self.validating && self.queue.front().is_some_and(|e| e.hit.id == id) {
            self.validating = false;
            if accepted {
                self.queue.pop_front();
                self.sync(w, cx);
            } else {
                cx.notify();
            }
        }
    }
}

enum Event {
    Hit(Box<BreakpointEvent>),
    Notice(String),
    ProxyNotice(proxy::ProxyNotice),
    Dropped(u64),
    Status(String, Option<Running>),
    ToggleFinished,
    Tick,
}

fn receive<T>(
    result: Result<T, tokio::sync::broadcast::error::RecvError>,
    map: impl FnOnce(T) -> Event,
) -> Option<Event> {
    match result {
        Ok(v) => Some(map(v)),
        Err(tokio::sync::broadcast::error::RecvError::Closed) => None,
        Err(e) => Some(Event::Notice(e.to_string())),
    }
}

impl Workspace {
    pub(super) fn events(&self, w: &Window, cx: &Cx) {
        let backend = self.backend.clone();
        self.run(
            w,
            cx,
            async move {
                let service = backend.state.service.lock().await;
                let telemetry = service.dropped_traffic();
                Ok((
                    service.subscribe_breakpoint_events(),
                    service.subscribe_notices(),
                    telemetry.subscribe(),
                    telemetry,
                    service.subscribe_status(),
                    Event::Status(format!("{:?}", service.status()), Running::snapshot(&service)),
                ))
            },
            |s, (mut hits, mut notices, mut drops, telemetry, mut changes, status), w, cx| {
                s.apply_event(status, w, cx);
                s.apply_event(Event::Dropped(telemetry.count()), w, cx);
                let service = s.backend.state.service.clone();
                let toggle_finished = s.toggle_finished.clone();
                s.subscriptions.push(cx.spawn_in(w,async move |this,cx| {
                    use tokio::sync::broadcast::error::RecvError;
                    let mut tick = cx.background_executor().timer(Duration::from_secs(1));
                    loop {
                        let event = tokio::select! {
                            biased;
                            item=changes.recv()=>match item {
                                Ok(ServiceStatus::Running) | Err(RecvError::Lagged(_)) => {
                                    // Recover a coherent snapshot even if stop raced this event.
                                    let owner = service.lock().await;
                                    Some(Event::Status(format!("{:?}",owner.status()),Running::snapshot(&owner)))
                                }
                                other => receive(other,|v|Event::Status(format!("{v:?}"),None)),
                            },
                            // Commands publish status before returning. Both the completion
                            // callback and this biased select run on the GPUI thread, so
                            // drain queued changes before unlocking, even for a no-op.
                            _=toggle_finished.notified()=>Some(Event::ToggleFinished),
                            item=hits.recv()=>receive(item,|hit|Event::Hit(Box::new(hit))),
                            item=notices.recv()=>receive(item,Event::ProxyNotice),
                            // Counts are cumulative. A lagged or delayed update must not
                            // double-count or reintroduce losses from before a reset.
                            item=drops.recv()=>match item {
                                Err(RecvError::Closed) => None,
                                _ => Some(Event::Dropped(telemetry.count())),
                            },
                            _=&mut tick=>{
                                tick = cx.background_executor().timer(Duration::from_secs(1));
                                Some(Event::Tick)
                            },
                        };
                        let Some(event)=event else{break};
                        if this.update_in(cx,|s,w,cx|s.apply_event(event,w,cx)).is_err(){break}
                    }
                }));
            },
        );
    }

    fn apply_hit(&mut self, event: BreakpointEvent, w: &mut Window, cx: &mut Cx) {
        let id = &event.hit.id;
        if self.status != "Running"
            || !live(&event)
            || id.is_empty()
            || self.pending.recent.iter().any(|(_, other)| other == id)
            || self.pending.queue.iter().any(|other| other.hit.id == *id)
        {
            return;
        }
        if self.pending.recent.len() == 1024 {
            self.pending.recent.pop_front();
        }
        self.pending.recent.push_back((event.published, id.clone()));
        if self.pending.queue.len() >= CAPACITY {
            let msg = self.t(
                "Breakpoint queue full. Aborting new request.",
                "断点队列已满，正在中止新请求。",
            );
            self.alert(msg, w, cx);
            cx.emit(WorkspaceEvent::Notice(msg.to_string()));
            self.respond(id.clone(), BreakpointDecision::Abort, w, cx);
            return;
        }
        cx.emit(WorkspaceEvent::Breakpoint { id: id.clone() });
        self.pending.queue.push_back(event);
        if self.pending.queue.len() == 1 {
            self.pending.sync(w, cx);
        }
        cx.notify();
    }

    fn apply_event(&mut self, event: Event, w: &mut Window, cx: &mut Cx) {
        // A dropped relay alone does not prove a timeout (e.g. service stop).
        let timed_out = self
            .pending
            .queue
            .iter()
            .any(|e| e.published.elapsed() >= TIMEOUT);
        self.pending.prune(w, cx);
        if timed_out && !matches!(event, Event::Status(..)) {
            // A toast obscures the next hit or its rule controls in a short window.
            self.pending.last_timeout = Some(Instant::now());
            cx.notify();
        } else if self
            .pending
            .last_timeout
            .is_some_and(|at| at.elapsed() >= Duration::from_secs(5))
        {
            self.pending.last_timeout = None;
            cx.notify();
        }
        match event {
            Event::Hit(hit) => self.apply_hit(*hit, w, cx),
            Event::ProxyNotice(proxy::ProxyNotice::ClientCertificateUntrusted {
                host,
                client,
                reason,
            }) => {
                // Keep the global alert free of hosts and addresses; the
                // notification detail locates the canonical host and client.
                // Only reviewed TLS rejection reasons enter the detail
                // whitelist; anything else is redacted to `Unknown`.
                let reviewed = reviewed_tls_reason(&reason).unwrap_or("Unknown");
                let issue = Issue::localized(
                    Fault::Event,
                    "Client rejected the certificate",
                    "客户端拒绝了证书",
                )
                .guidance(
                    "Check client trust and app policy or remove this host from HTTPS inspection.",
                    "请检查客户端信任与应用策略，或将此主机移出 HTTPS 监听名单。",
                )
                .proxy_notice(ProxyNoticeKey::new(&host, &client, reviewed));
                if self.record_proxy_notice(issue, w, cx) {
                    let title = self.t("Client rejected the certificate", "客户端拒绝了证书");
                    let help = self.t(
                        "Check client trust and app policy or remove this host from HTTPS inspection.",
                        "请检查客户端信任与应用策略，或将此主机移出 HTTPS 监听名单。",
                    );
                    cx.emit(WorkspaceEvent::Notice(format!("{title} · {help}")));
                }
            }
            Event::Notice(text) => {
                cx.emit(WorkspaceEvent::Notice(text.clone()));
                self.publish(
                    Issue::new(
                        Fault::Event,
                        self.t("Some service events were missed", "部分服务事件未送达"),
                    )
                    .detail(text),
                    w,
                    cx,
                );
            }
            Event::Dropped(n) => {
                if self.dropped != n {
                    self.dropped = n;
                    cx.emit(WorkspaceEvent::Dropped(n));
                    cx.notify();
                }
            }
            Event::Status(status, running) => {
                if self.status != status || self.running != running {
                    self.reset_proxy_notice_windows();
                    self.running = running;
                    cx.emit(WorkspaceEvent::ServiceChanged(status.clone()));
                    self.status = status;
                    if let Some(active) = self.running {
                        self.resolve(
                            if active.ports.is_some() {
                                Fault::Start
                            } else {
                                Fault::Capture
                            },
                            w,
                            cx,
                        );
                    } else if self.status.starts_with("Failed")
                        && self.proxy_pending.is_none()
                        && !self.pages.capture.is_starting()
                    {
                        self.observe_fault(
                            Issue::new(Fault::Event, self.t("Service failed", "服务故障"))
                                .detail(safe_reason(&self.status)),
                            w,
                            cx,
                        );
                    }
                    self.listener_changed(w, cx);
                    cx.notify()
                }
                if self.status != "Running" && !self.pending.queue.is_empty() {
                    self.pending.queue.clear();
                    self.pending.sync(w, cx);
                }
            }
            Event::ToggleFinished => {
                self.proxy_pending = None;
                self.pages.capture.finish_start();
                cx.notify();
            }
            Event::Tick => {
                if !self.pending.queue.is_empty() {
                    cx.notify();
                }
                self.refresh_devices(cx);
                self.refresh_system(false, w, cx);
            }
        }
    }

    fn respond(&self, id: String, decision: BreakpointDecision, w: &mut Window, cx: &mut Cx) {
        let b = self.backend.clone();
        self.run(
            w,
            cx,
            async move {
                let result =
                    commands::proxy::breakpoint_respond(&b.state, id.clone(), decision).await;
                Ok((id, result))
            },
            |s, (id, result), w, cx| {
                s.pending.validated(&id, result.is_ok(), w, cx);
                if let Err(error) = result {
                    s.failure(
                        s.t("Breakpoint response failed", "断点处理失败"),
                        error,
                        w,
                        cx,
                    );
                }
            },
        );
    }

    fn cancel_script(&mut self, w: &mut Window, cx: &mut Cx) {
        if !self.pending.validating && self.pending.script.take().is_some() {
            w.focus(&self.pending.script_trigger, cx);
            cx.notify();
        }
    }

    fn script_actions(&self, hit: &BreakpointHit, mut buttons: Div, cx: &mut Cx) -> Div {
        let expected = hit.id.clone();
        if let Some(script) = &self.pending.script {
            let script = script.clone();
            let busy = self.pending.validating;
            return buttons
                .child(
                    button("cancel-script", self.t("Cancel", "取消"))
                        .track_focus(&self.pending.script_cancel)
                        .disabled(busy)
                        .on_click(cx.listener(|s, _, w, cx| s.cancel_script(w, cx))),
                )
                .child(
                    Button::new("send-script")
                        .small()
                        .danger()
                        .label(self.t("Run and forward", "执行并放行"))
                        .disabled(busy)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.pending.prune(w, cx);
                            if !s.pending.validating
                                && s.pending
                                    .queue
                                    .front()
                                    .is_some_and(|e| e.hit.id == expected)
                                && s.pending.script.as_ref() == Some(&script)
                            {
                                s.pending.validating = true;
                                s.respond(
                                    expected.clone(),
                                    BreakpointDecision::Script {
                                        script: Box::new(script.clone()),
                                    },
                                    w,
                                    cx,
                                );
                                cx.notify();
                            }
                        })),
                );
        }
        let matches: Vec<_> = self
            .settings
            .request_scripts
            .iter()
            .filter(|s| s.matches(&hit.message.method, &hit.message.url))
            .cloned()
            .collect();
        if !matches.is_empty() {
            let owner = cx.weak_entity();
            buttons = buttons.child(ui::dropdown(
                button("choose-script", self.t("Script…", "脚本…"))
                    .disabled(self.pending.validating),
                &self.pending.script_trigger,
                move |mut menu, w, _| {
                    menu = menu
                        .scrollable(true)
                        .max_h(w.viewport_size().height - w.rem_size() * 4.);
                    for script in &matches {
                        let owner = owner.clone();
                        let expected = expected.clone();
                        let script = script.clone();
                        menu = menu.item(PopupMenuItem::new(script.name.clone()).on_click(
                            move |_, w, cx| {
                                if let Some(owner) = owner.upgrade() {
                                    owner.update(cx, |s, cx| {
                                        if s.pending
                                            .queue
                                            .front()
                                            .is_some_and(|e| e.hit.id == expected && live(e))
                                            && !s.pending.validating
                                        {
                                            s.pending.script = Some(script.clone());
                                            let focus = s.pending.script_cancel.clone();
                                            w.defer(cx, move |w, cx| w.focus(&focus, cx));
                                            s.pending.confirming_abort = false;
                                            cx.notify();
                                        }
                                    });
                                }
                            },
                        ));
                    }
                    menu
                },
            ));
        }
        buttons
    }

    /// The displayed hit remains at the head until a decision consumes it.
    pub(crate) fn pending_breakpoint_count(&self) -> usize {
        self.pending.queue.len()
    }

    pub(super) fn hit_fills_view(&self, w: &Window) -> bool {
        !self.pending.queue.is_empty()
            && (!self.pending.collapsed || self.pending.script.is_some())
            && w.viewport_size().height < w.rem_size() * 26.
    }

    pub(super) fn decisions(&self, w: &Window, cx: &mut Cx) -> Option<AnyElement> {
        let event = self.pending.queue.front()?;
        let hit = &event.hit;
        let readonly = read_only_response(hit);
        let phase = hit.phase;
        let remaining = TIMEOUT
            .saturating_sub(event.published.elapsed())
            .as_secs_f64()
            .ceil() as u64;
        let phase_name = match phase {
            BreakpointPhase::Request => self.t("Request", "请求"),
            BreakpointPhase::Response => self.t("Response", "响应"),
            BreakpointPhase::Both => self.t("Both", "请求和响应"),
        };
        let rule = hit.rule_id.clone();
        let collapsed = self.pending.collapsed;
        let toggle_id = hit.id.clone();
        let title = h_flex()
            .gap_2()
            .flex_shrink_0()
            .child(crate::ui::icon(crate::ui::Glyph::CirclePause).text_color(cx.theme().warning))
            .child(
                div()
                    .flex_shrink_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!(
                        "{phase_name} · {} {}",
                        self.pending_breakpoint_count(),
                        self.t("pending", "待处理")
                    )),
            )
            .child(
                div()
                    .id("hit-rule")
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(cx.theme().muted_foreground)
                    .text_xs()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(rule.clone())
                    .tooltip(move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(rule.clone()).build(w, cx)
                    }),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(if remaining <= 10 {
                        cx.theme().danger
                    } else {
                        cx.theme().warning
                    })
                    .child(format!(
                        "{} {remaining:02} s",
                        self.t("Abort in", "自动中止")
                    )),
            )
            .child(
                ui::icon_button(
                    "toggle-hit",
                    if collapsed {
                        ui::Glyph::ChevronRight
                    } else {
                        ui::Glyph::ChevronDown
                    },
                    if collapsed {
                        self.t("Expand hit", "展开命中")
                    } else {
                        self.t("Collapse hit", "收起命中")
                    },
                )
                .aria_expanded(!collapsed)
                .on_click(cx.listener(move |s, _, _, cx| {
                    if !s
                        .pending
                        .queue
                        .front()
                        .is_some_and(|e| e.hit.id == toggle_id && e.hit.phase == phase && live(e))
                    {
                        return;
                    }
                    s.pending.collapsed = !s.pending.collapsed;
                    s.pending.confirming_abort = false;
                    s.pending.script = None;
                    cx.notify();
                })),
            );
        let mut pane = v_flex()
            .on_prepaint(Self::protect_toolbar)
            .px_3()
            .py_1()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().sidebar)
            .child(title);
        let full = self.hit_fills_view(w);
        pane = pane
            .when(full, |v| v.flex_1().min_h_0())
            .when(!full, |v| v.flex_shrink_0());
        let confirming = self.pending.confirming_abort;
        let mut buttons = h_flex()
            .gap_1()
            .flex_shrink_0()
            .flex_wrap()
            .when(confirming, |v| {
                v.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("Abort this exchange?", "中止当前会话？")),
                )
            })
            .when(self.pending.validating, |v| {
                v.child(self.t("Validating…", "校验中…"))
            })
            .child(div().flex_1())
            .when(confirming, |v| {
                v.child(
                    button("cancel-abort", self.t("Cancel", "取消"))
                        .track_focus(&self.pending.cancel_focus)
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.pending.cancel_abort(w, cx);
                        })),
                )
            });
        if !confirming && phase == BreakpointPhase::Request {
            buttons = self.script_actions(hit, buttons, cx);
        }
        for (action, en, zh) in [
            (Action::Forward, "Forward", "放行"),
            (Action::Replace, "Replace and forward", "修改后放行"),
            (Action::Abort, "Abort", "中止"),
        ] {
            if self.pending.script.is_some() || (confirming && !matches!(action, Action::Abort)) {
                continue;
            }
            let expected = hit.id.clone();
            buttons = buttons.child(
                Button::new(if confirming { "confirm-abort" } else { en })
                    .small()
                    .label(if matches!(action, Action::Abort) && !confirming {
                        self.t("Abort…", "中止…")
                    } else {
                        self.t(en, zh)
                    })
                    .when(matches!(action, Action::Forward), |b| b.primary())
                    .when(matches!(action, Action::Abort), |b| {
                        if confirming {
                            b.danger()
                        } else {
                            b.ghost()
                                .track_focus(&self.pending.abort_focus)
                                .when(!self.pending.validating, |b| {
                                    b.text_color(cx.theme().danger)
                                })
                        }
                    })
                    .disabled(
                        self.pending.validating || (readonly && matches!(action, Action::Replace)),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if matches!(action, Action::Abort) && !confirming {
                            if s.pending.script.is_none()
                                && s.pending.queue.front().is_some_and(|e| {
                                    e.hit.id == expected && e.hit.phase == phase && live(e)
                                })
                            {
                                s.pending.confirming_abort = true;
                                w.focus(&s.pending.cancel_focus, cx);
                                cx.notify();
                            }
                            return;
                        }
                        if s.pending.confirming_abort != confirming || s.pending.script.is_some() {
                            return;
                        }
                        if let Some(decision) = s.pending.take((&expected, phase), action, w, cx) {
                            s.respond(expected.clone(), decision, w, cx);
                        }
                    })),
            );
        }
        if let Some(script) = &self.pending.script {
            let note = format!(
                "{} · {}",
                hit.message.method,
                self.t(
                    "Run on the original request and forward? The JSON draft will be ignored.",
                    "在原请求上执行并放行？将忽略当前 JSON 草稿。"
                )
            );
            let review = v_flex()
                .gap_1()
                .py_1()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(note))
                .child(self.script_summary(script, true, cx));
            let body = div()
                .id(("script-hit-review", self.pending.message.entity_id()))
                .when(full, |v| v.flex_1().min_h_0())
                .when(!full, |v| v.max_h_40())
                .overflow_y_scrollbar()
                .child(review);
            return Some(
                pane.child(body)
                    .child(buttons)
                    .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                        if e.keystroke.key == "escape" {
                            s.cancel_script(w, cx);
                            cx.stop_propagation()
                        }
                    }))
                    .into_any_element(),
            );
        }
        Some(
            pane.capture_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape"
                    && !w.has_active_dialog(cx)
                    && s.pending.confirming_abort
                {
                    s.pending.cancel_abort(w, cx);
                    cx.stop_propagation();
                }
            }))
            .when(readonly, |pane| {
                let reason = self.t(
                    "No text to edit. Forward unchanged or abort.",
                    "无可编辑响应正文，仅可原样放行或中止。",
                );
                let hint = div()
                    .id("response-readonly")
                    .role(Role::Status)
                    .aria_label(reason)
                    .text_sm()
                    .child(reason);
                #[cfg(test)]
                let hint = gpui_kit::test::TestSupportExt::test_support(hint);
                pane.child(hint)
            })
            .when(!collapsed, |pane| {
                pane.when_some(self.pending.invalid_json, |pane, (line, column)| {
                    pane.child(div().text_xs().text_color(cx.theme().danger).child(
                        if self.chinese {
                            format!("JSON 格式不正确，第 {line} 行，第 {column} 列")
                        } else {
                            format!("Invalid JSON at line {line}, column {column}")
                        },
                    ))
                })
                .child(
                    Textarea::new(&self.pending.message)
                        .small()
                        .font_family(cx.theme().mono_font_family.clone())
                        .readonly(readonly || self.pending.validating)
                        .aria_label(self.t("Intercepted message (JSON)", "拦截消息（JSON）"))
                        .when(full, |v| v.flex_1().min_h_0())
                        .when(!full, |v| {
                            v.h(if w.viewport_size().height >= w.rem_size() * 40. {
                                rems(10.)
                            } else {
                                rems(7.)
                            })
                        }),
                )
            })
            .child(buttons)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, BreakpointDecision, BreakpointEvent, CAPACITY, Event, TIMEOUT};
    use crate::{Fault, ProxyNoticeKey, WorkspaceEvent, mount};
    use gpui_kit::{
        AppContext, TestAppContext,
        component::{Root, WindowExt},
        px, size,
        test::TestWindowExt,
    };
    use proxy::breakpoint::{BreakpointHit, BreakpointMessage, BreakpointPhase};
    use qianlier::Backend;
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::Arc,
        time::{Duration, Instant},
    };

    fn hit(id: &str, relay: &Arc<()>) -> BreakpointEvent {
        BreakpointEvent {
            hit: BreakpointHit {
                id: id.into(),
                rule_id: "rule".into(),
                phase: BreakpointPhase::Request,
                message: BreakpointMessage {
                    method: "GET".into(),
                    url: "https://example.test".into(),
                    headers: Default::default(),
                    body: None,
                    status: None,
                },
            },
            relay: Arc::downgrade(relay),
            published: Instant::now(),
        }
    }

    #[gpui_kit::test]
    fn response_without_text_only_allows_forward_or_abort(cx: &mut TestAppContext) {
        use BreakpointPhase::{Request, Response};
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let owner = rt.block_on(async { Arc::new(Backend::for_ui_tests()) });
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let window = cx.open_window(size(px(480.), px(320.)), |w, cx| {
            let v = mount(owner, rt.handle().clone(), Default::default(), w, cx);
            workspace = Some(v.clone());
            Root::new(v, w, cx)
        });
        let view = workspace.unwrap();
        let relay = Arc::new(());
        cx.update_window(window.into(), |_, w, cx| {
            view.update(cx, |s, cx| {
                s.apply_event(Event::Status("Running".into(), None), w, cx);
                for (id, phase, body) in [
                    ("request", Request, None),
                    ("binary", Response, None),
                    ("oversize", Response, None),
                    ("empty", Response, Some("")),
                    ("text", Response, Some("ok")),
                ] {
                    let mut event = hit(id, &relay);
                    event.hit.phase = phase;
                    event.hit.message.body = body.map(str::to_owned);
                    s.apply_hit(event, w, cx);
                }
            });
            w.render_frame(cx);
            assert_ne!(w.find("Replace and forward").disabled(), Some(true));
            let draft = view.read(cx).pending.message.clone();
            view.update(cx, |s, cx| {
                assert!(matches!(
                    s.pending.take(("request", Request), Action::Replace, w, cx),
                    Some(BreakpointDecision::ReplaceAndForward { .. })
                ));
            });
            w.render_frame(cx);
            assert_eq!(w.find("Replace and forward").disabled(), Some(true));
            assert!(w.find("Forward").visible() && w.find("Abort").visible());
            assert!(w.find("response-readonly").visible());
            assert_ne!(draft.entity_id(), view.read(cx).pending.message.entity_id());
            view.update(cx, |s, cx| {
                let p = &mut s.pending;
                p.message.update(cx, |state, cx| {
                    state.set_value(
                        r#"{"method":"GET","url":"/","headers":{},"body":"edited"}"#,
                        w,
                        cx,
                    )
                });
                assert!(
                    p.take(("binary", Response), Action::Replace, w, cx)
                        .is_none()
                );
                assert!(
                    p.take(("binary", Request), Action::Forward, w, cx)
                        .is_none()
                );
                assert!(
                    p.take(("oversize", Response), Action::Abort, w, cx)
                        .is_none()
                );
                assert_eq!(p.queue.len(), 4);
                assert_eq!(
                    p.take(("binary", Response), Action::Forward, w, cx),
                    Some(BreakpointDecision::Forward)
                );
                assert!(!p.message.read(cx).value().contains("edited"));
                assert_eq!(
                    p.take(("oversize", Response), Action::Abort, w, cx),
                    Some(BreakpointDecision::Abort)
                );
            });
            w.render_frame(cx);
            assert_ne!(w.find("Replace and forward").disabled(), Some(true));
            assert!(w.try_find("response-readonly").is_none());
            view.update(cx, |s, cx| {
                for (id, expected) in [("empty", ""), ("text", "ok")] {
                    let Some(BreakpointDecision::ReplaceAndForward { message }) =
                        s.pending.take((id, Response), Action::Replace, w, cx)
                    else {
                        panic!("missing replacement")
                    };
                    assert_eq!(message.body.as_deref(), Some(expected));
                    let before = s.pending.queue.front().unwrap().published;
                    assert_eq!(s.pending.queue.front().unwrap().hit.id, id);
                    assert!(
                        s.pending
                            .take((id, Response), Action::Forward, w, cx)
                            .is_none()
                    );
                    s.pending.validated("stale", true, w, cx);
                    assert!(s.pending.validating);
                    s.pending.validated(id, false, w, cx);
                    assert_eq!(s.pending.queue.front().unwrap().published, before);
                    assert!(
                        s.pending
                            .take((id, Response), Action::Replace, w, cx)
                            .is_some()
                    );
                    s.pending.validated(id, true, w, cx);
                }
                assert!(s.pending.message.read(cx).value().is_empty());
            });
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn decisions_are_bound_to_live_rendered_hit(cx: &mut TestAppContext) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let owner = rt.block_on(async { Arc::new(Backend::for_ui_tests()) });
        cx.update(gpui_kit::init);
        let mut workspace = None;
        let window = cx.open_window(size(px(1220.), px(790.)), |w, cx| {
            let v = mount(owner, rt.handle().clone(), Default::default(), w, cx);
            workspace = Some(v.clone());
            Root::new(v, w, cx)
        });
        let view = workspace.unwrap();
        let relay = Arc::new(());
        cx.update_window(window.into(), |_, w, cx| {
            view.update(cx, |s, cx| {
                s.apply_event(Event::Status("Running".into(), None), w, cx);
                for id in ["a", "a", "b", "c"] {
                    s.apply_hit(hit(id, &relay), w, cx);
                }
                assert_eq!(s.pending_breakpoint_count(), 3);
            });
            w.render_frame(cx);
            for page in ["Breakpoints", "Rewrite", "Scripts"] {
                w.click(page, cx);
                w.render_frame(cx);
                let pending = &view.read(cx).pending;
                assert_eq!(pending.queue.len(), 3);
                assert_eq!(pending.queue.front().unwrap().hit.id, "a");
                assert!(w.find("Forward").visible());
            }
            w.click("Forward", cx);
            view.update(cx, |s, cx| {
                assert_eq!(s.pending_breakpoint_count(), 2);
                let p = &mut s.pending;
                assert_eq!(p.queue.front().unwrap().hit.id, "b");
                assert!(
                    p.take(("a", BreakpointPhase::Request), Action::Abort, w, cx)
                        .is_none()
                );
                p.message
                    .update(cx, |state, cx| state.set_value("bad json", w, cx));
                assert!(
                    p.take(("b", BreakpointPhase::Request), Action::Replace, w, cx)
                        .is_none()
                );
                let mut edited = hit("b", &relay).hit.message;
                edited.method = "POST".into();
                p.message.update(cx, |state, cx| {
                    state.set_value(serde_json::to_string(&edited).unwrap(), w, cx)
                });
                assert_eq!(
                    p.take(("b", BreakpointPhase::Request), Action::Replace, w, cx),
                    Some(BreakpointDecision::ReplaceAndForward { message: edited })
                );
                assert_eq!(
                    p.take(("c", BreakpointPhase::Request), Action::Abort, w, cx),
                    Some(BreakpointDecision::Abort)
                );
                s.apply_hit(hit("a", &relay), w, cx);
                assert_eq!(s.pending_breakpoint_count(), 0);
                s.apply_hit(hit("d", &relay), w, cx);
                assert_eq!(
                    s.pending
                        .take(("d", BreakpointPhase::Request), Action::Forward, w, cx),
                    Some(BreakpointDecision::Forward)
                );

                s.apply_hit(hit("expires", &relay), w, cx);
                s.apply_hit(hit("next", &relay), w, cx);
                s.pending.queue.front_mut().unwrap().published -= TIMEOUT;
                assert!(
                    s.pending
                        .take(
                            ("expires", BreakpointPhase::Request),
                            Action::Forward,
                            w,
                            cx
                        )
                        .is_none()
                );
                assert_eq!(s.pending.queue.front().unwrap().hit.id, "next");
                assert_eq!(s.pending_breakpoint_count(), 1);
                let late = hit("late", &relay);
                s.apply_event(Event::Status("Stopping".into(), None), w, cx);
                assert_eq!(s.pending_breakpoint_count(), 0);
                drop(relay);
                s.apply_event(Event::Status("Idle".into(), None), w, cx);
                s.apply_event(Event::Status("Running".into(), None), w, cx);
                s.apply_event(Event::Hit(Box::new(late)), w, cx);
                assert_eq!(s.pending_breakpoint_count(), 0);
                let restarted = Arc::new(());
                for i in 0..=CAPACITY {
                    s.apply_hit(hit(&i.to_string(), &restarted), w, cx);
                }
                assert_eq!(s.pending_breakpoint_count(), CAPACITY);
                assert_eq!(s.pending.queue.front().unwrap().hit.id, "0");
                assert_eq!(s.pending.queue.back().unwrap().hit.id, "63");
                drop(restarted);
                s.apply_event(Event::Tick, w, cx);
                assert_eq!(s.pending_breakpoint_count(), 0);
            });
        })
        .unwrap();
    }

    fn cert_notice(host: &str, client: &str, reason: &str) -> Event {
        Event::ProxyNotice(proxy::ProxyNotice::ClientCertificateUntrusted {
            host: host.into(),
            client: client.into(),
            reason: reason.into(),
        })
    }

    struct NoticeHarness {
        view: gpui_kit::Entity<crate::Workspace>,
        window: gpui_kit::AnyWindowHandle,
        events: Rc<RefCell<Vec<WorkspaceEvent>>>,
        _runtime: tokio::runtime::Runtime,
    }

    impl NoticeHarness {
        fn new(cx: &mut TestAppContext) -> Self {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let owner = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
            cx.update(gpui_kit::init);
            cx.update(|cx| cx.set_reduce_motion(true));
            let events = Rc::new(RefCell::new(Vec::new()));
            let received = events.clone();
            let mut workspace = None;
            let window = cx
                .open_window(size(px(1220.), px(790.)), |w, cx| {
                    let v = mount(owner, runtime.handle().clone(), Default::default(), w, cx);
                    cx.subscribe(&v, move |_, _, e: &WorkspaceEvent, _| {
                        received.borrow_mut().push(e.clone())
                    })
                    .detach();
                    workspace = Some(v.clone());
                    Root::new(v, w, cx)
                })
                .into();
            let harness = Self {
                view: workspace.unwrap(),
                window,
                events,
                _runtime: runtime,
            };
            cx.update_window(harness.window, |_, w, cx| w.render_frame(cx))
                .unwrap();
            harness
        }

        fn send(&self, cx: &mut TestAppContext, events: &[Event]) {
            cx.update_window(self.window, |_, w, cx| {
                self.view.update(cx, |s, cx| {
                    for event in events {
                        s.apply_event(clone_event(event), w, cx);
                    }
                });
            })
            .unwrap();
        }

        fn notices(&self) -> usize {
            self.events
                .borrow()
                .iter()
                .filter(|event| matches!(event, WorkspaceEvent::Notice(_)))
                .count()
        }

        fn last_notice(&self) -> String {
            self.events
                .borrow()
                .iter()
                .rev()
                .find_map(|event| match event {
                    WorkspaceEvent::Notice(message) => Some(message.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        }
    }

    fn clone_event(event: &Event) -> Event {
        match event {
            Event::ProxyNotice(proxy::ProxyNotice::ClientCertificateUntrusted {
                host,
                client,
                reason,
            }) => Event::ProxyNotice(proxy::ProxyNotice::ClientCertificateUntrusted {
                host: host.clone(),
                client: client.clone(),
                reason: reason.clone(),
            }),
            Event::Status(status, running) => Event::Status(status.clone(), *running),
            Event::Tick => Event::Tick,
            _ => panic!("unsupported test event"),
        }
    }

    fn render(cx: &mut TestAppContext, window: gpui_kit::AnyWindowHandle) {
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn repeated_rejection_aggregates_once_per_window_and_key(cx: &mut TestAppContext) {
        let app = NoticeHarness::new(cx);
        let mut batch = Vec::new();
        for port in 40_000..40_041u16 {
            batch.push(cert_notice(
                if port % 2 == 0 {
                    "Example.COM.:443"
                } else {
                    "example.com"
                },
                &format!("127.0.0.1:{port}"),
                "UnknownCA",
            ));
        }
        app.send(cx, &batch);
        cx.update(|cx| {
            let s = app.view.read(cx);
            let (count, window_start, last_at, unread, card) = s
                .notifications
                .notice_state("example.com", "UnknownCA", Some("127.0.0.1"))
                .expect("aggregated entry");
            assert_eq!(count, 41);
            assert!(last_at >= window_start);
            assert!(unread);
            assert!(card, "first event must show one card");
            assert_eq!(s.notifications.event_count(), 41);
            assert_eq!(s.notifications.notice_entries().len(), 1);
        });
        assert_eq!(app.notices(), 1);
        assert!(!app.last_notice().contains("example.com"));
        assert!(!app.last_notice().contains("127.0.0.1"));
        render(cx, app.window);
        cx.update_window(app.window, |_, w, cx| {
            let label = w.find("notifications").label().unwrap().to_string();
            assert!(label.contains("×41"), "{label}");
            assert!(!label.contains("example.com"), "{label}");
            assert_eq!(w.notifications(cx).len(), 1, "only one card for 41 events");
        })
        .unwrap();

        // Different host, reason or reliable client scope each count separately.
        app.send(
            cx,
            &[
                cert_notice("other.test", "127.0.0.1:50001", "UnknownCA"),
                cert_notice("example.com", "127.0.0.1:50002", "CertificateUnknown"),
                cert_notice("example.com", "10.0.0.2:50003", "UnknownCA"),
                cert_notice("example.com", "10.0.0.2:50004", "UnknownCA"),
            ],
        );
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(s.notifications.notice_entries().len(), 4);
            assert_eq!(
                s.notifications
                    .notice_state("example.com", "UnknownCA", Some("127.0.0.1"))
                    .unwrap()
                    .0,
                41
            );
            assert_eq!(
                s.notifications
                    .notice_state("other.test", "UnknownCA", Some("127.0.0.1"))
                    .unwrap()
                    .0,
                1
            );
            assert_eq!(
                s.notifications
                    .notice_state("example.com", "CertificateUnknown", Some("127.0.0.1"))
                    .unwrap()
                    .0,
                1
            );
            assert_eq!(
                s.notifications
                    .notice_state("example.com", "UnknownCA", Some("10.0.0.2"))
                    .unwrap()
                    .0,
                2
            );
        });
        assert_eq!(app.notices(), 4);
        assert_eq!(app.last_notice().matches("other.test").count(), 0);
    }

    #[gpui_kit::test]
    fn missing_client_scope_marks_host_aggregate_and_excludes_localized_copy(
        cx: &mut TestAppContext,
    ) {
        let app = NoticeHarness::new(cx);
        app.send(
            cx,
            &[
                cert_notice("Example.COM.:443", "", "unknown_ca"),
                cert_notice("example.com", "unknown-peer", "UnknownCA"),
                cert_notice("example.com:8443", "not an address", "unknown ca"),
                cert_notice("example.com", "127.0.0.1:40001", "UnknownCA"),
            ],
        );
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(
                s.notifications
                    .notice_state("example.com", "UnknownCA", None)
                    .unwrap()
                    .0,
                3,
                "missing or unreliable client scope groups under the host aggregate"
            );
            assert_eq!(
                s.notifications
                    .notice_state("example.com", "UnknownCA", Some("127.0.0.1"))
                    .unwrap()
                    .0,
                1
            );
            assert_eq!(s.notifications.notice_entries().len(), 2);
        });
        let key = ProxyNoticeKey::new("Example.COM.:443", "", "unknown_ca");
        assert_eq!(key.detail(true), "example.com · 该主机汇总 · UnknownCA");
        assert_eq!(
            key.detail(false),
            "example.com · All clients on this host · UnknownCA"
        );
        let scoped =
            ProxyNoticeKey::new("Example.COM.:443", "[::ffff:127.0.0.1]:54321", "UnknownCA");
        assert_eq!(scoped.detail(false), "example.com · 127.0.0.1 · UnknownCA");
        // A localized reason must not split the aggregation key.
        let localized = ProxyNoticeKey::new("example.com", "", "客户端拒绝了证书");
        assert_eq!(
            localized.detail(false),
            "example.com · All clients on this host · Unknown"
        );
    }

    #[gpui_kit::test]
    fn dismissed_or_read_notice_does_not_repopup_or_steal_focus(cx: &mut TestAppContext) {
        let app = NoticeHarness::new(cx);
        app.send(
            cx,
            &[cert_notice("example.com", "127.0.0.1:40001", "UnknownCA")],
        );
        render(cx, app.window);
        cx.update_window(app.window, |_, w, cx| {
            assert_eq!(w.notifications(cx).len(), 1);
            let id = app
                .view
                .read(cx)
                .notifications
                .notice_id("example.com", "UnknownCA", Some("127.0.0.1"))
                .unwrap();
            w.click(("notification-fold", id), cx);
        })
        .unwrap();
        cx.background_executor
            .advance_clock(Duration::from_millis(300));
        cx.run_until_parked();
        cx.run_until_parked();
        render(cx, app.window);
        cx.update_window(app.window, |_, w, cx| {
            assert!(w.notifications(cx).is_empty(), "card must be dismissed");
            let s = app.view.read(cx);
            let (count, _, _, unread, card) = s
                .notifications
                .notice_state("example.com", "UnknownCA", Some("127.0.0.1"))
                .unwrap();
            assert_eq!(count, 1);
            assert!(unread, "dismissing without reading keeps unread state");
            assert!(!card);
        })
        .unwrap();

        // Continued failures within the window stay quiet.
        app.send(
            cx,
            &[
                cert_notice("example.com", "127.0.0.1:40002", "UnknownCA"),
                cert_notice("example.com", "127.0.0.1:40003", "UnknownCA"),
            ],
        );
        render(cx, app.window);
        cx.update_window(app.window, |_, w, cx| {
            assert!(w.notifications(cx).is_empty(), "must not re-popup");
            assert!(w.find("notifications").label().unwrap().contains("×3"));
            let (count, _, _, unread, card) = app
                .view
                .read(cx)
                .notifications
                .notice_state("example.com", "UnknownCA", Some("127.0.0.1"))
                .unwrap();
            assert_eq!(count, 3);
            assert!(unread);
            assert!(!card);
        })
        .unwrap();
        assert_eq!(app.notices(), 1);

        // Open and read the entry, return focus to the bell, then keep failing.
        cx.update_window(app.window, |_, w, cx| {
            w.click("notifications", cx);
            w.press("escape", cx);
            w.render_frame(cx);
            assert_eq!(w.find("notifications").focused(), Some(true));
        })
        .unwrap();
        app.send(
            cx,
            &[cert_notice("example.com", "127.0.0.1:40004", "UnknownCA")],
        );
        render(cx, app.window);
        cx.update_window(app.window, |_, w, cx| {
            assert!(w.notifications(cx).is_empty());
            assert_eq!(w.find("notifications").focused(), Some(true));
            let label = w.find("notifications").label().unwrap().to_string();
            assert_eq!(label, "通知", "read state must not reset within the window");
            let (count, _, _, unread, _) = app
                .view
                .read(cx)
                .notifications
                .notice_state("example.com", "UnknownCA", Some("127.0.0.1"))
                .unwrap();
            assert_eq!(count, 4);
            assert!(!unread, "read state must not reset within the window");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn window_expiry_restart_recovery_and_locale_open_new_windows(cx: &mut TestAppContext) {
        let app = NoticeHarness::new(cx);
        let notice = || cert_notice("example.com", "127.0.0.1:40001", "UnknownCA");
        app.send(cx, &[notice(), notice()]);
        assert_eq!(app.notices(), 1);
        cx.update(|cx| {
            assert_eq!(
                app.view
                    .read(cx)
                    .notifications
                    .notice_state("example.com", "UnknownCA", Some("127.0.0.1"))
                    .unwrap()
                    .0,
                2
            );
        });

        // Expiry opens a new window and re-alerts once.
        cx.update(|cx| {
            app.view
                .update(cx, |s, _| s.notifications.expire_proxy_notices());
        });
        app.send(cx, &[notice(), notice()]);
        assert_eq!(app.notices(), 2);
        cx.update(|cx| {
            let s = app.view.read(cx);
            let (count, _, _, _, _) = s
                .notifications
                .notice_state("example.com", "UnknownCA", Some("127.0.0.1"))
                .unwrap();
            assert_eq!(count, 2, "new window restarts its own count");
        });

        // Language switch keeps the same entry and count, and later events merge.
        cx.update(|cx| {
            app.view.update(cx, |s, cx| {
                s.chinese = false;
                cx.notify();
            });
        });
        render(cx, app.window);
        cx.update_window(app.window, |_, w, _| {
            let label = w.find("notifications").label().unwrap().to_string();
            assert!(
                label.contains("Client rejected the certificate ×2"),
                "{label}"
            );
            assert!(!label.contains("客户端"));
        })
        .unwrap();
        app.send(cx, &[notice()]);
        assert_eq!(app.notices(), 2);
        cx.update(|cx| {
            let s = app.view.read(cx);
            let (count, _, _, _, _) = s
                .notifications
                .notice_state("example.com", "UnknownCA", Some("127.0.0.1"))
                .unwrap();
            assert_eq!(count, 3);
            assert_eq!(s.notifications.notice_entries().len(), 1);
        });
        cx.update(|cx| {
            app.view.update(cx, |s, cx| {
                s.chinese = true;
                cx.notify();
            });
        });

        // Service restart opens a new window.
        app.send(cx, &[Event::Status("Idle".into(), None)]);
        app.send(cx, &[Event::Status("Running".into(), None)]);
        app.send(cx, &[notice()]);
        assert_eq!(app.notices(), 3);
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(
                s.notifications
                    .notice_state("example.com", "UnknownCA", Some("127.0.0.1"))
                    .unwrap()
                    .0,
                1
            );
        });

        // Explicit recovery opens a new window too.
        cx.update_window(app.window, |_, w, cx| {
            app.view.update(cx, |s, cx| s.resolve(Fault::Event, w, cx));
        })
        .unwrap();
        app.send(cx, &[notice()]);
        assert_eq!(app.notices(), 4);
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(
                s.notifications
                    .notice_state("example.com", "UnknownCA", Some("127.0.0.1"))
                    .unwrap()
                    .0,
                1
            );
        });
    }

    #[gpui_kit::test]
    fn notice_history_keeps_the_32_entry_capacity(cx: &mut TestAppContext) {
        let app = NoticeHarness::new(cx);
        for index in 0..33 {
            app.send(
                cx,
                &[cert_notice(
                    &format!("host{index}.test"),
                    "127.0.0.1:40001",
                    "UnknownCA",
                )],
            );
        }
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(s.notifications.entry_len(), 32);
            let entries = s.notifications.notice_entries();
            assert_eq!(entries.len(), 32);
            assert!(entries.iter().all(|entry| entry.0 != "host0.test"));
            assert!(entries.iter().any(|entry| entry.0 == "host32.test"));
            assert!(entries.iter().all(|entry| entry.3 == 1));
        });
        assert_eq!(app.notices(), 33);
    }

    #[gpui_kit::test]
    fn new_handshake_rejection_reasons_are_whitelisted_and_aggregate_separately(
        cx: &mut TestAppContext,
    ) {
        let app = NoticeHarness::new(cx);
        let reasons = [
            "CertificateExpired",
            "CertificateRevoked",
            "UnsupportedCertificate",
        ];
        for (index, reason) in reasons.iter().enumerate() {
            let port = 40_100 + index as u16;
            app.send(
                cx,
                &[
                    cert_notice("expired.test", &format!("127.0.0.1:{port}"), reason),
                    cert_notice("expired.test", &format!("127.0.0.1:{}", port + 10), reason),
                ],
            );
        }
        cx.update(|cx| {
            let s = app.view.read(cx);
            for reason in reasons {
                let state = s
                    .notifications
                    .notice_state("expired.test", reason, Some("127.0.0.1"))
                    .expect("reviewed reason must be kept in the aggregation key");
                assert_eq!(state.0, 2, "{reason}");
            }
            let detail =
                ProxyNoticeKey::new("expired.test", "127.0.0.1:40100", "CertificateExpired");
            assert!(detail.detail(false).contains("CertificateExpired"));
        });
        // Unreviewed or localized text never enters the detail.
        let localized = ProxyNoticeKey::new("expired.test", "", "证书已过期");
        assert!(localized.detail(false).ends_with(" · Unknown"));
        assert_eq!(app.notices(), 3, "one alert per new window and reason");
    }
}
