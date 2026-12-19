use super::*;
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
}

impl Pending {
    pub fn new(w: &mut Window, cx: &mut Cx) -> Self {
        Self {
            queue: VecDeque::new(),
            validating: false,
            recent: VecDeque::new(),
            message: cx.new(|cx| TextareaState::new(w, cx)),
        }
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
                    w.push_notification(e.to_string(), cx);
                    return None;
                }
            },
        };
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
        if self.validating
            && self
                .queue
                .front()
                .is_some_and(|e| e.hit.id == id && e.hit.phase == BreakpointPhase::Response)
        {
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
    Dropped(u64),
    Status(String, Option<Running>),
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
                            item=hits.recv()=>receive(item,|hit|Event::Hit(Box::new(hit))),
                            item=notices.recv()=>receive(item,|v|Event::Notice(format!("{v:?}"))),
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
            w.push_notification(msg, cx);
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
        self.pending.prune(w, cx);
        match event {
            Event::Hit(hit) => self.apply_hit(*hit, w, cx),
            Event::Notice(text) => {
                cx.emit(WorkspaceEvent::Notice(text.clone()));
                w.push_notification(text, cx)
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
                    self.running = running;
                    cx.emit(WorkspaceEvent::ServiceChanged(status.clone()));
                    self.status = status;
                    self.refresh_system(true, w, cx);
                    cx.notify()
                }
                if self.status != "Running" && !self.pending.queue.is_empty() {
                    self.pending.queue.clear();
                    self.pending.sync(w, cx);
                }
            }
            Event::Tick => {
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
                    cx.emit(WorkspaceEvent::Notice(error.clone()));
                    w.push_notification(error, cx);
                }
            },
        );
    }

    /// The displayed hit remains at the head until a decision consumes it.
    pub(crate) fn pending_breakpoint_count(&self) -> usize {
        self.pending.queue.len()
    }

    pub(super) fn decisions(&self, cx: &mut Cx) -> Option<AnyElement> {
        let hit = &self.pending.queue.front()?.hit;
        let readonly = read_only_response(hit);
        let phase = hit.phase;
        let mut buttons = h_flex()
            .gap_1()
            .child(div().flex_1().min_w_0().truncate().child(format!(
                "{:?} · {}  ({})",
                hit.phase,
                hit.rule_id,
                self.pending_breakpoint_count()
            )));
        for (action, en, zh) in [
            (Action::Forward, "Forward", "放行"),
            (Action::Replace, "Replace and forward", "修改后放行"),
            (Action::Abort, "Abort", "中止"),
        ] {
            let expected = hit.id.clone();
            buttons = buttons.child(
                button(en, self.t(en, zh))
                    .disabled(
                        self.pending.validating || (readonly && matches!(action, Action::Replace)),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some(decision) = s.pending.take((&expected, phase), action, w, cx) {
                            s.respond(expected.clone(), decision, w, cx);
                        }
                    })),
            );
        }
        Some(
            v_flex()
                .p_2()
                .bg(cx.theme().muted)
                .child(buttons)
                .when(readonly, |pane| {
                    let reason = self.t(
                        "No editable response text. Forward unchanged or abort.",
                        "响应没有可编辑的文本，只能原样放行或中止。",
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
                .child(
                    Textarea::new(&self.pending.message)
                        .readonly(readonly || self.pending.validating)
                        .h(rems(8.)),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, BreakpointDecision, BreakpointEvent, CAPACITY, Event, TIMEOUT};
    use crate::mount;
    use gpui_kit::{AppContext, TestAppContext, component::Root, px, size, test::TestWindowExt};
    use proxy::breakpoint::{BreakpointHit, BreakpointMessage, BreakpointPhase};
    use qianlier::Backend;
    use std::{sync::Arc, time::Instant};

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
}
