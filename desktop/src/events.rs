use super::*;
use proxy::breakpoint::{BreakpointDecision, BreakpointHit};
use std::{collections::VecDeque, time::Instant};

pub struct Pending {
    queue: VecDeque<(Instant, BreakpointHit)>,
    message: Entity<TextareaState>,
}
impl Pending {
    pub fn new(w: &mut Window, cx: &mut Cx) -> Self {
        Self {
            queue: VecDeque::new(),
            message: cx.new(|cx| TextareaState::new(w, cx)),
        }
    }
    fn sync(&self, w: &mut Window, cx: &mut Cx) {
        let text = self
            .queue
            .front()
            .map(|(_, hit)| {
                serde_json::to_string_pretty(&hit.message).unwrap_or_else(|e| e.to_string())
            })
            .unwrap_or_default();
        self.message.update(cx, |s, cx| s.set_value(text, w, cx));
        cx.notify()
    }
}
enum Event {
    Hit(Box<BreakpointHit>),
    Notice(String),
    Dropped(u64),
    Status(String),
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
                Ok((
                    service.subscribe_breakpoints(),
                    service.subscribe_notices(),
                    service.dropped_traffic().subscribe(),
                    service.subscribe_status(),
                    format!("{:?}", service.status()),
                ))
            },
            |s, (mut hits, mut notices, mut drops, mut changes, status), w, cx| {
                s.apply_event(Event::Status(status), w, cx);
                s.subscriptions.push(cx.spawn_in(w,async move|this,cx|{
                loop{
                    let event=tokio::select!{
                        item=hits.recv()=>receive(item,|hit|Event::Hit(Box::new(hit))),
                        item=notices.recv()=>receive(item,|v|Event::Notice(format!("{v:?}"))),
                        item=drops.recv()=>receive(item,|v|Event::Dropped(v.count)),
                        item=changes.recv()=>receive(item,|v|Event::Status(format!("{v:?}"))),
                        _=cx.background_executor().timer(Duration::from_secs(1))=>Some(Event::Tick),
                    };
                    let Some(event)=event else{break};
                    if this.update_in(cx,|s,w,cx|s.apply_event(event,w,cx)).is_err(){break}
                }
            }));
            },
        );
    }

    fn apply_event(&mut self, event: Event, w: &mut Window, cx: &mut Cx) {
        match event {
            Event::Hit(hit) => {
                cx.emit(WorkspaceEvent::Breakpoint { id: hit.id.clone() });
                if self.pending.queue.len() < 64 {
                    self.pending.queue.push_back((Instant::now(), *hit));
                    if self.pending.queue.len() == 1 {
                        self.pending.sync(w, cx)
                    }
                    cx.notify()
                } else {
                    w.push_notification(self.t("Breakpoint queue full", "断点队列已满"), cx)
                }
            }
            Event::Notice(text) => {
                cx.emit(WorkspaceEvent::Notice(text.clone()));
                w.push_notification(text, cx)
            }
            Event::Dropped(n) => {
                cx.emit(WorkspaceEvent::Dropped(n));
                w.push_notification(format!("{} · {n}", self.t("Dropped", "丢弃记录")), cx)
            }
            Event::Status(status) => {
                if self.status != status {
                    cx.emit(WorkspaceEvent::ServiceChanged(status.clone()));
                    self.status = status;
                    cx.notify()
                }
                if self.status == "Idle" && !self.pending.queue.is_empty() {
                    self.pending.queue.clear();
                    self.pending.sync(w, cx);
                }
            }
            Event::Tick => {
                let old = self.pending.queue.len();
                self.pending
                    .queue
                    .retain(|(at, _)| at.elapsed() < Duration::from_secs(60));
                if old != self.pending.queue.len() {
                    self.pending.sync(w, cx)
                }
            }
        }
    }
    pub(super) fn decisions(&self, cx: &mut Cx) -> Option<AnyElement> {
        let (_, hit) = self.pending.queue.front()?;
        let mut buttons = h_flex().gap_2().child(format!(
            "{:?} · {}  ({})",
            hit.phase,
            hit.rule_id,
            self.pending.queue.len()
        ));
        for (ix, (en, zh)) in [
            ("Forward", "放行"),
            ("Replace and forward", "修改后放行"),
            ("Abort", "中止"),
        ]
        .into_iter()
        .enumerate()
        {
            buttons = buttons.child(button(en, self.t(en, zh)).on_click(cx.listener(
                move |s, _, w, cx| {
                    let decision = match ix {
                        0 => BreakpointDecision::Forward,
                        1 => match serde_json::from_str(&s.pending.message.read(cx).value()) {
                            Ok(message) => BreakpointDecision::ReplaceAndForward { message },
                            Err(e) => {
                                w.push_notification(e.to_string(), cx);
                                return;
                            }
                        },
                        _ => BreakpointDecision::Abort,
                    };
                    if let Some((_, hit)) = s.pending.queue.pop_front() {
                        s.pending.sync(w, cx);
                        let b = s.backend.clone();
                        s.command(w, cx, async move {
                            commands::proxy::breakpoint_respond(&b.state, hit.id, decision).await
                        })
                    }
                },
            )));
        }
        Some(
            v_flex()
                .p_2()
                .bg(cx.theme().muted)
                .child(buttons)
                .child(Textarea::new(&self.pending.message).h(rems(8.)))
                .into_any_element(),
        )
    }
}
