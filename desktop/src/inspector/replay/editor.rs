use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use commands::proxy::{
    ReplayBodyInput, ReplayHeaderValue, ReplayRequestInput, replay_body_incomplete, replay_preview,
    replay_url,
};
use gpui_kit::component::checkbox::Checkbox;
use std::collections::BTreeMap;

type Headers = BTreeMap<String, Vec<String>>;

// A JSON map silently overwrites repeated keys. Visit each member in
// source order and combine values case-insensitively for the HTTP request.
pub(super) fn parse_headers(text: &str) -> Option<Headers> {
    use serde::de::{Deserializer, MapAccess, Visitor};
    struct Entries;
    impl<'de> Visitor<'de> for Entries {
        type Value = Headers;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a header object")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Headers, M::Error> {
            let mut headers = Headers::new();
            while let Some((name, value)) = map.next_entry::<String, ReplayHeaderValue>()? {
                let values = match value {
                    ReplayHeaderValue::Single(v) => vec![v],
                    ReplayHeaderValue::Multi(v) => v,
                };
                if values.is_empty() || values.iter().any(|v| !valid_replay_header(&name, v)) {
                    return Err(serde::de::Error::custom("invalid header"));
                }
                headers
                    .entry(name.to_ascii_lowercase())
                    .or_default()
                    .extend(values);
            }
            Ok(headers)
        }
    }
    let mut decoder = serde_json::Deserializer::from_str(text);
    let result = decoder.deserialize_map(Entries).ok()?;
    decoder.end().ok()?;
    Some(result)
}

fn display(fields: &Headers, json: bool) -> String {
    if json {
        return pretty(fields);
    }
    fields
        .iter()
        .flat_map(|(key, vs)| vs.iter().map(move |v| format!("{key}: {v}")))
        .collect::<Vec<_>>()
        .join("\n")
}

fn body_text(record: &proxy::TrafficRecord) -> (String, bool) {
    match record.request.body.as_ref().map(|body| &body.content) {
        Some(proxy::BodyContent::Text(value)) => (value.clone(), false),
        Some(proxy::BodyContent::Binary(data)) => (STANDARD.encode(data), true),
        Some(proxy::BodyContent::Base64(value)) => (value.clone(), true),
        _ => (String::new(), false),
    }
}

use commands::proxy::{valid_replay_header, valid_replay_method, valid_replay_url};
use gpui_kit::component::tab::{Tab, TabBar};
use ui::{Glyph, icon_button, unit};

mod fields;
mod results;
mod view;

#[derive(Clone, Copy)]
pub(super) enum Action {
    Back,
    Reset,
    Send(bool),
    Cancel,
    History(usize),
}
impl EventEmitter<Action> for Editor {}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Ready,
    Confirming,
    Sending,
    Stopped,
    Failed([&'static str; 2]),
    Expired,
}

struct Field {
    key: Entity<InputState>,
    value: Entity<InputState>,
    equals: bool,
    _changes: Vec<Subscription>,
}

#[derive(Default)]
struct Preview {
    generation: u64,
    page: Option<body::Page>,
    text: Option<Entity<TextareaState>>,
    mode: usize,
    index: usize,
    job: Option<Task<()>>,
}

pub(in crate::inspector) struct Editor {
    original_focus: FocusHandle,
    edited_focus: FocusHandle,
    result_focus: FocusHandle,
    retry_focus: FocusHandle,
    source: Option<Arc<TrafficRecord>>,
    result: Option<Arc<TrafficRecord>>,
    pub(super) history: Vec<String>,
    pub(super) phase: Phase,
    edited: bool,
    max: usize,
    locale: Locale,
    method: Entity<InputState>,
    url: Entity<InputState>,
    last_url: String,
    params: Vec<Field>,
    rows: Vec<Field>,
    headers: Entity<TextareaState>,
    json: bool,
    body: Entity<TextareaState>,
    binary: bool,
    sensitive: bool,
    error: Option<&'static str>,
    request_tab: usize,
    result_tab: usize,
    split_width: Pixels,
    split_state: Entity<gpui_kit::component::ResizableState>,
    scroll: [ScrollHandle; 4],
    response_scroll: ScrollHandle,
    previews: [Preview; 2],
    diff_index: usize,
    split: Option<f32>,
}

impl Editor {
    pub(super) fn new(
        record: &proxy::TrafficRecord,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let r = &record.request;
        let method = if r.method.eq_ignore_ascii_case("WS") {
            "GET"
        } else {
            &r.method
        };
        let incomplete = replay_body_incomplete(r);
        let (mut body, binary) = body_text(record);
        if incomplete {
            body.clear();
        }
        let last_url = replay_url(record);
        let url = cx.new(|cx| InputState::new(w, cx).default_value(last_url.clone()));
        cx.subscribe_in(&url, w, |s, field, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change) {
                let changed = field.read(cx).value().to_string();
                if changed != s.last_url {
                    s.sensitive = false;
                    s.last_url = changed;
                    s.read_query(w, cx);
                    if s.request_tab == 3 {
                        s.refresh_preview(true, cx);
                    }
                    cx.notify();
                }
            }
        })
        .detach();
        let method = cx.new(|cx| InputState::new(w, cx).default_value(method.to_owned()));
        cx.subscribe(&method, |s, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) && s.request_tab == 3 {
                s.refresh_preview(true, cx);
            }
        })
        .detach();
        let mut editor = Self {
            original_focus: cx.focus_handle().tab_stop(true),
            edited_focus: cx.focus_handle().tab_stop(true),
            result_focus: cx.focus_handle(),
            retry_focus: cx.focus_handle().tab_stop(true),
            source: None,
            result: None,
            history: Vec::new(),
            phase: Phase::Ready,
            edited: true,
            max: 0,
            locale: Locale::En,
            method,
            url,
            last_url,
            params: Vec::new(),
            rows: Vec::new(),
            headers: cx.new(|cx| TextareaState::new(w, cx)),
            json: false,
            body: cx.new(|cx| TextareaState::new(w, cx).default_value(body)),
            binary,
            sensitive: false,
            error: None,
            request_tab: if incomplete { 2 } else { 1 },
            result_tab: 0,
            split_width: px(0.),
            split_state: cx.new(|_| Default::default()),
            scroll: Default::default(),
            response_scroll: Default::default(),
            previews: Default::default(),
            diff_index: 0,
            split: None,
        };
        cx.subscribe(&editor.body, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        editor.read_query(w, cx);
        editor.read_headers(r.headers.clone().into_iter().collect(), w, cx);
        editor
    }

    fn source(&self) -> Option<&proxy::TrafficRecord> {
        self.source.as_ref()?.as_proxy()
    }
    fn response(&self) -> Option<&proxy::TrafficRecord> {
        self.result.as_ref().or(self.source.as_ref())?.as_proxy()
    }
    fn busy(&self) -> bool {
        matches!(self.phase, Phase::Sending | Phase::Confirming)
    }
    pub(super) fn editing(&self, w: &mut Window, cx: &mut App) -> bool {
        !self.busy()
            && (self.method.focus_handle(cx).is_focused(w)
                || self.url.focus_handle(cx).is_focused(w)
                || self.body.focus_handle(cx).is_focused(w)
                || self.headers.focus_handle(cx).is_focused(w)
                || self.rows.iter().chain(&self.params).any(|row| {
                    row.key.focus_handle(cx).is_focused(w)
                        || row.value.focus_handle(cx).is_focused(w)
                }))
    }
    pub(super) fn activate(
        &mut self,
        source: Arc<TrafficRecord>,
        locale: Locale,
        max: usize,
        threads: &Threads,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.source = Some(source);
        self.max = max;
        self.sync_history(threads, cx);
        self.localize(locale, cx);
        w.focus(&self.method.focus_handle(cx), cx);
    }
    pub(super) fn localize(&mut self, locale: Locale, cx: &mut Context<Self>) {
        if self.locale != locale {
            self.error = None;
        }
        self.locale = locale;
        if self.request_tab == 3 {
            self.refresh_preview(true, cx);
        }
        self.refresh_preview(false, cx);
        cx.notify();
    }
    pub(super) fn deactivate(&mut self, cx: &mut Context<Self>) {
        self.source = None;
        self.result = None;
        self.sensitive = false;
        self.history.clear();
        self.phase = Phase::Ready;
        self.error = None;
        self.result_tab = 0;
        for p in &mut self.previews {
            p.clear();
        }
        cx.notify();
    }
    pub(in crate::inspector) fn sync_history(&mut self, threads: &Threads, cx: &mut Context<Self>) {
        let Some(r) = self.source() else {
            return;
        };
        let root = r.metadata.replay_of.as_ref().unwrap_or(&r.id);
        self.history = threads
            .children(root)
            .iter()
            .filter(|id| **id != r.id)
            .cloned()
            .collect();
        if self
            .result
            .as_ref()
            .and_then(|r| r.as_proxy())
            .is_some_and(|r| !self.history.contains(&r.id))
        {
            self.result = None;
            self.previews[0].clear();
            self.phase = Phase::Expired;
        }
        cx.notify();
    }
    fn focus_action(&self, w: &mut Window, cx: &mut Context<Self>) {
        let focus = if self.edited {
            &self.edited_focus
        } else {
            &self.original_focus
        }
        .clone();
        w.defer(cx, move |w, cx| w.focus(&focus, cx));
    }
    pub(super) fn cancel(&mut self, stopped: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.phase = if stopped {
            Phase::Stopped
        } else {
            Phase::Ready
        };
        self.focus_action(w, cx);
        cx.notify();
    }
    pub(super) fn sending(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Sending;
        cx.notify();
    }
    pub(super) fn failed(
        &mut self,
        message: [&'static str; 2],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.phase = Phase::Failed(message);
        self.focus_retry(w, cx);
        cx.notify();
    }
    pub(super) fn focus_retry(&self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.phase, Phase::Failed(_)) {
            let focus = self.retry_focus.clone();
            w.defer(cx, move |w, cx| w.focus(&focus, cx));
        }
    }
    pub(super) fn show_result(
        &mut self,
        result: Option<Arc<TrafficRecord>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.result = result;
        self.phase = if self.result.is_some() {
            Phase::Ready
        } else {
            Phase::Expired
        };
        self.result_tab = 2;
        self.diff_index = 0;
        self.response_scroll = Default::default();
        self.previews[0].clear();
        w.focus(&self.result_focus, cx);
        cx.notify();
    }
}
