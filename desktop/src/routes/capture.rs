//! Device options belong to the window. The shared Inspector owns display
//! filtering, record identity, stop and clear.
use super::*;
use crate::ui::{Glyph, icon, icon_button, toolbar, unit};
use gpui_kit::component::{
    label::Label,
    select::{Select, SelectEvent, SelectItem, SelectState},
    switch::Switch,
};
#[cfg(test)]
use gpui_kit::test::TestSupportExt;
use qianlier::{
    commands::capture::{self, SYSTEM_EXTENSION_DEVICE},
    model::traffic::RawTraffic,
};
use std::cell::{Cell, RefCell};

mod detail;
pub(crate) use detail::{details, details_with_cursor};
// Keep the shared Inspector's renderer signature checked on standalone builds.
const _: fn(Arc<TrafficRecord>, u64, u64, Locale) -> AnyElement = details;
#[cfg(test)]
mod tests;

#[derive(Clone, serde::Deserialize)]
struct Device {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    active: bool,
    // Missing means the service has not ruled out activation.
    available: Option<bool>,
}

impl SelectItem for Device {
    type Value = String;
    fn value(&self) -> &String {
        &self.name
    }
    fn disabled(&self) -> bool {
        self.available == Some(false)
    }

    fn title(&self) -> SharedString {
        if self.description.is_empty() || self.name == SYSTEM_EXTENSION_DEVICE {
            self.name.clone().into()
        } else {
            format!("{} · {}", self.name, self.description).into()
        }
    }
}

struct Controls {
    device: Entity<SelectState<Vec<Device>>>,
    bpf: Entity<InputState>,
    promiscuous: bool,
    extension_enabled: bool,
    extension_unavailable: bool,
    interfaces: usize,
}

#[derive(Default)]
pub(crate) struct State {
    controls: Option<Controls>,
    loading: bool,
    packet_cursor: RefCell<Option<detail::PacketCursor>>,
    // Includes authorization and delivery of the resulting service events.
    starting: Cell<bool>,
    error: Option<String>,
    #[cfg(test)]
    synthetic_interfaces: Option<Vec<Device>>,
    #[cfg(test)]
    synthetic_source_required: bool,
    #[cfg(test)]
    synthetic_source_hits: usize,
    #[cfg(test)]
    real_source_attempts: usize,
}

struct Start {
    device: String,
    filter: Option<String>,
    promiscuous: Option<bool>,
}

impl Controls {
    fn selected<'a>(&self, cx: &'a App) -> Option<&'a str> {
        self.device.read(cx).selected_value().map(String::as_str)
    }

    fn options(&self, cx: &App) -> Option<Start> {
        let device = self.selected(cx)?.to_owned();
        let ordinary = device != SYSTEM_EXTENSION_DEVICE;
        Some(Start {
            device,
            filter: ordinary
                .then(|| self.bpf.read(cx).value().trim().to_owned())
                .filter(|s| !s.is_empty()),
            promiscuous: ordinary.then_some(self.promiscuous),
        })
    }
}

fn busy(status: &str) -> bool {
    matches!(status, "Starting" | "Running" | "Stopping")
}

impl State {
    pub(crate) fn packet_cursor(
        &self,
        dataset: u64,
        id: &str,
        epoch: u64,
        cx: &mut Cx,
    ) -> detail::PacketCursor {
        let mut stored = self.packet_cursor.borrow_mut();
        if let Some(cursor) = stored
            .as_ref()
            .filter(|cursor| cursor.matches(dataset, id, epoch))
        {
            return cursor.clone();
        }
        let cursor = detail::PacketCursor::new(dataset, id, epoch, detail::create_cursor(cx));
        *stored = Some(cursor.clone());
        cursor
    }

    pub(crate) fn clear_packet_cursor(&self) {
        *self.packet_cursor.borrow_mut() = None;
    }

    #[cfg(test)]
    pub(crate) fn hold_enumeration(&mut self) {
        self.loading = true;
    }

    #[cfg(test)]
    pub(crate) fn use_synthetic_interfaces(&mut self, names: &[&str]) {
        self.synthetic_interfaces = Some(
            names
                .iter()
                .map(|name| Device {
                    name: (*name).to_owned(),
                    description: String::new(),
                    active: false,
                    available: Some(true),
                })
                .collect(),
        );
        self.synthetic_source_required = true;
    }

    #[cfg(test)]
    pub(crate) fn test_source_counts(&self) -> (usize, usize) {
        (self.synthetic_source_hits, self.real_source_attempts)
    }

    #[cfg(test)]
    pub(crate) fn test_load_succeeded(&self) -> bool {
        !self.loading && self.error.is_none()
    }

    pub(crate) fn empty_hint(&self, s: &Workspace, cx: &App) -> &'static str {
        if self.loading {
            s.t("Loading interfaces…", "正在加载接口…")
        } else if self.starting.get() || busy(&s.status) || s.running.is_some() {
            s.t("Waiting for packets", "等待数据包")
        } else if self.can_start(cx) {
            s.t("Start capture to see packets", "开始抓包后显示数据包")
        } else if self.controls.as_ref().is_some_and(|c| c.interfaces > 0) {
            s.t("Choose an interface to start", "选择接口后开始抓包")
        } else {
            s.t("No packets", "暂无数据包")
        }
    }

    pub(crate) fn is_starting(&self) -> bool {
        self.starting.get()
    }

    pub(crate) fn finish_start(&self) {
        self.starting.set(false);
    }

    pub(crate) fn missing_interface(&self, cx: &App) -> bool {
        !self.loading
            && self
                .controls
                .as_ref()
                .is_some_and(|c| c.interfaces > 0 && c.selected(cx).is_none())
    }

    pub(crate) fn can_start(&self, cx: &App) -> bool {
        !self.loading
            && !self.starting.get()
            && self.controls.as_ref().is_some_and(|c| {
                c.interfaces > 0
                    && c.selected(cx).is_some_and(|name| {
                        name != SYSTEM_EXTENSION_DEVICE || !c.extension_unavailable
                    })
            })
    }

    fn load(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        let state = &mut s.pages.capture;
        if state.loading
            || state.starting.get()
            || (busy(&s.status) && state.controls.as_ref().is_some_and(|c| c.interfaces > 0))
        {
            return;
        }
        state.loading = true;
        state.error = None;
        #[cfg(test)]
        let (synthetic_interfaces, synthetic_source_required) = {
            if state.synthetic_source_required {
                state.synthetic_source_hits += 1;
            } else {
                state.real_source_attempts += 1;
            }
            (
                state.synthetic_interfaces.clone(),
                state.synthetic_source_required,
            )
        };
        cx.notify();
        s.run(
            w,
            cx,
            async move {
                #[cfg(test)]
                if synthetic_source_required {
                    let result = synthetic_interfaces
                        .ok_or_else(|| "Synthetic capture interface source missing".to_owned())
                        .map(|devices| (devices, None));
                    return Ok(result);
                }
                let result =
                    capture::list_devices_with_warning()
                        .await
                        .and_then(|(values, warning)| {
                            let devices = values
                                .into_iter()
                                .map(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
                                .collect::<Job<Vec<Device>>>()?;
                            Ok((devices, warning))
                        });
                Ok(result)
            },
            |s, result, w, cx| {
                let (rows, warning) = match result {
                    Ok((rows, warning)) => (Ok(rows), warning),
                    Err(error) => (Err(error), None),
                };
                if let Some(reason) = rows.as_ref().err().or(warning.as_ref()) {
                    s.observe_fault(
                        Issue::localized(
                            Fault::Interfaces,
                            "Cannot list interfaces. Refresh to retry.",
                            "无法列出网卡，请刷新重试。",
                        )
                        .detail(safe_reason(reason)),
                        w,
                        cx,
                    );
                } else {
                    s.resolve(Fault::Interfaces, w, cx);
                }
                s.pages.capture.loaded(rows, w, cx);
            },
        );
    }

    fn loaded(&mut self, result: Job<Vec<Device>>, w: &mut Window, cx: &mut Cx) {
        self.loading = false;
        self.error = None;
        let devices = result.unwrap_or_else(|error| {
            self.error = Some(error);
            vec![]
        });
        if let Some(controls) = &mut self.controls {
            let extension = devices.iter().find(|d| d.name == SYSTEM_EXTENSION_DEVICE);
            controls.extension_enabled = extension.is_some_and(|d| d.active);
            controls.extension_unavailable = extension.is_some_and(Device::disabled);
            controls.interfaces = devices.iter().filter(|d| !d.disabled()).count();
            // Kit preserves the selected value by name, and drops vanished
            // interfaces. Never silently fall back to system-wide capture.
            controls.device.update(cx, |d, cx| {
                if devices
                    .iter()
                    .any(|item| item.disabled() && d.selected_value() == Some(&item.name))
                {
                    d.set_selected_index(None, w, cx);
                }
                d.set_items(devices, w, cx);
            });
        }
    }

    fn controls(&self, s: &Workspace, w: &mut Window, cx: &mut Cx) -> AnyElement {
        let Some(c) = &self.controls else {
            return div().into_any_element();
        };
        let locked = self.loading || self.starting.get() || busy(&s.status);
        let system = c.selected(cx) == Some(SYSTEM_EXTENSION_DEVICE);
        let narrow = w.viewport_size().width < w.rem_size() * 46.;
        let wide = w.viewport_size().width >= w.rem_size() * 64.;
        let promisc = s.t("Promiscuous mode", "混杂模式");
        use gpui_kit::base::ElementExt as _;
        let bar = toolbar(cx)
            .on_prepaint(Workspace::protect_toolbar)
            .when(narrow, |b| b.px_2().gap_1())
            .child(
                div()
                    .w(unit(if narrow { 130. } else { 196. }))
                    .flex_shrink_0()
                    .child(
                        Select::new(&c.device)
                            .id("capture-interface")
                            .icon(icon(Glyph::ChevronDown))
                            .small()
                            .h_8()
                            .bg(ui::palette(cx).field)
                            .menu_width(rems(22.))
                            .accessibility_label(s.t("Capture interface", "抓包接口"))
                            .placeholder(if self.loading {
                                s.t("Loading…", "加载中…")
                            } else {
                                s.t("Interface", "选择接口")
                            })
                            .disabled(locked || c.interfaces == 0),
                    ),
            )
            .when(!system, |bar| {
                bar.child(
                    Switch::new("capture-promiscuous")
                        .small()
                        .checked(c.promiscuous)
                        .accessibility_label(promisc)
                        .when(!narrow, |v| v.label(promisc))
                        .when(narrow, |v| v.tooltip(promisc))
                        .disabled(locked)
                        .on_change(cx.listener(|s, value, _, cx| {
                            if let Some(c) = &mut s.pages.capture.controls {
                                c.promiscuous = *value;
                                cx.notify();
                            }
                        })),
                )
            })
            .when(!narrow, |b| {
                b.child(div().w_px().h_5().bg(cx.theme().border))
            })
            .child(
                icon_button(
                    "capture-refresh",
                    Glyph::RefreshCw,
                    s.t("Refresh interfaces", "刷新接口"),
                )
                .loading(self.loading)
                .disabled(locked)
                .on_click(cx.listener(|s, _, w, cx| Self::load(s, w, cx))),
            )
            .when(wide, |bar| {
                let label = if self.loading {
                    s.t("Loading…", "加载中…").to_owned()
                } else if s.chinese {
                    format!("{} 个可用接口", c.interfaces)
                } else {
                    format!("Interfaces · {}", c.interfaces)
                };
                bar.child(caption(label, cx).flex_shrink_0())
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!narrow, |v| v.flex().justify_end())
                    .child(if system {
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(if c.extension_enabled {
                                s.t("System filter on · No BPF", "系统过滤器已启用 · 不支持 BPF")
                            } else {
                                s.t(
                                    "Approval required · No BPF",
                                    "需授权扩展和过滤器 · 不支持 BPF",
                                )
                            })
                            .into_any_element()
                    } else {
                        div()
                            .w_full()
                            .max_w(unit(460.))
                            .child(
                                crate::ui::field(&c.bpf, 31., cx)
                                    .id("capture-bpf")
                                    .aria_label(s.t("BPF capture filter", "BPF 抓包过滤器"))
                                    .prefix(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child("BPF"),
                                    )
                                    .small()
                                    .h_8()
                                    .bg(ui::palette(cx).field)
                                    .disabled(locked),
                            )
                            .into_any_element()
                    }),
            )
            .child(s.capture_run_button(w, cx));
        let mut messages = v_flex().text_xs().px_3();
        if s.system_writing() || s.proxy_pending.is_some() {
            messages = messages.child(caption(
                s.t("Waiting for proxy changes…", "正在等待代理变更完成…"),
                cx,
            ));
        }
        if c.extension_unavailable {
            messages = messages.child(
                Label::new(s.t(
                    "System capture unavailable. Use a signed app with the network extension.",
                    "系统抓包不可用，请使用包含网络扩展的签名应用。",
                ))
                .id("capture-extension-unavailable")
                .text_color(cx.theme().muted_foreground),
            );
        }
        if !self.loading && c.interfaces == 0 && self.error.is_none() {
            messages = messages.child(
                Label::new(s.t(
                    "No capture interfaces available. Check permissions and refresh.",
                    "没有可用的抓包接口，请检查权限后刷新。",
                ))
                .id("capture-no-interfaces")
                .text_color(cx.theme().muted_foreground),
            );
        }
        v_flex()
            .flex_shrink_0()
            .child(bar)
            .child(messages)
            .into_any_element()
    }
}

impl Panel for State {
    fn enter(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        if s.pages.capture.controls.is_none() {
            let device = cx.new(|cx| SelectState::new(Vec::<Device>::new(), None, w, cx));
            cx.subscribe(&device, |s, _, _: &SelectEvent<Vec<Device>>, cx| {
                s.pages.capture.error = None;
                cx.notify();
            })
            .detach();
            s.pages.capture.controls = Some(Controls {
                device,
                bpf: cx.new(|cx| InputState::new(w, cx).placeholder("tcp port 443")),
                promiscuous: true,
                extension_enabled: false,
                extension_unavailable: false,
                interfaces: 0,
            });
        }
        Self::load(s, w, cx);
    }

    fn render(&self, s: &Workspace, w: &mut Window, cx: &mut Cx) -> AnyElement {
        if s.packet_detail_only(w) {
            return s.workbench(w, cx);
        }
        v_flex()
            .size_full()
            .child(self.controls(s, w, cx))
            .when(self.starting.get() && !s.transitioning(), |v| {
                v.child(
                    div()
                        .px_3()
                        .text_xs()
                        .child(s.t("Starting capture…", "正在启动抓包…")),
                )
            })
            .child(div().flex_1().min_h_0().child(s.workbench(w, cx)))
            .into_any_element()
    }
}

pub(crate) fn start(s: &Workspace, w: &mut Window, cx: &mut Cx) {
    let state = &s.pages.capture;
    if state.starting.get() || state.loading || busy(&s.status) {
        w.push_notification(
            s.t(
                "Wait for the service or interface list",
                "请等待服务或接口列表就绪",
            ),
            cx,
        );
        return;
    }
    let Some(options) = state
        .controls
        .as_ref()
        .filter(|_| state.can_start(cx))
        .and_then(|c| c.options(cx))
    else {
        w.push_notification(
            s.t("Select a capture interface first", "请先选择抓包接口"),
            cx,
        );
        return;
    };
    state.starting.set(true);
    cx.notify();
    let backend = s.backend.clone();
    let system = options.device == SYSTEM_EXTENSION_DEVICE;
    let active = s.t("Stop the active service first", "请先停止当前服务");
    s.run(
        w,
        cx,
        async move {
            let state = &backend.state;
            // Avoid prompting for extension authorization if another window
            // started the proxy before its status event reached this window.
            let result = if state.service.lock().await.is_active {
                Err(active.to_owned())
            } else {
                capture::start_capture(state, options.device, options.filter, options.promiscuous)
                    .await
            };
            let settings = state.settings.lock().await.clone();
            Ok((result, settings))
        },
        move |s, (result, settings), w, cx| {
            let page = &mut s.pages.capture;
            s.toggle_finished.notify_one();
            page.error = result.err();
            s.settings = settings;
            if let Some(reason) = page.error.as_deref().map(safe_reason) {
                s.publish(
                    Issue::new(Fault::Capture, s.t("Capture start failed", "抓包启动失败"))
                        .detail(reason)
                        .help(s.t(
                            "Check interface permissions and the capture filter, then retry.",
                            "请检查网卡权限和抓包过滤条件后重试。",
                        )),
                    w,
                    cx,
                );
            } else {
                if system && let Some(c) = &mut page.controls {
                    c.extension_enabled = true;
                }
                s.resolve(Fault::Capture, w, cx);
                s.refresh(w, cx);
            }
        },
    );
}

pub(crate) fn packet(raw: &RawTraffic) -> String {
    let interface = raw.metadata.get("interface").map_or("", String::as_str);
    let origin = match raw.metadata.get("capture_source").map(String::as_str) {
        Some("network_extension") => SYSTEM_EXTENSION_DEVICE,
        Some(name) => name,
        None => "",
    };
    format!(
        "{} ms · {} · {} / {} B  {} {}\n{} → {}",
        raw.timestamp,
        raw.protocol,
        raw.raw_bytes.len(),
        raw.size,
        origin,
        interface,
        raw.source,
        raw.destination
    )
}

// Counts describe the filtered Inspector projection. Ring-buffer retention and
// filtering make packet timestamps unsuitable as a service clock or live rate.
pub(crate) fn metrics(s: &Workspace, compact: bool, cx: &App) -> impl IntoElement + use<> {
    let (total, encrypted) = s.capture_counts();
    let share = encrypted.map_or_else(
        || "—".to_owned(),
        |n| format!("{:.0}%", 100. * n as f64 / total as f64),
    );
    let unavailable = s.t(
        "Encryption cannot be determined from the captured protocols.",
        "无法从已解析的协议判断加密比例。",
    );
    let values = [
        (s.t("Packets", "数据包"), total.to_string()),
        (s.t("Live rate", "实时速率"), "—".into()),
        (s.t("Dropped", "丢弃"), s.dropped.to_string()),
        ("TLS / QUIC", share),
        (s.t("Duration", "捕获时长"), "—".into()),
    ];
    let row = h_flex()
        .id("capture-metrics")
        .items_stretch()
        .flex_shrink_0()
        .h_11()
        .when(compact, |row| {
            row.w_full().border_b_1().border_color(cx.theme().border)
        })
        .when(!compact, |row| row.flex_1().min_w_0());
    #[cfg(test)]
    let row = row.test_support();
    row.children(values.into_iter().enumerate().map(|(ix, (title, value))| {
        let hint = if ix == 3 && encrypted.is_none() {
            unavailable.to_string()
        } else {
            value.clone()
        };
        let item = v_flex()
            .id(("capture-metric", ix))
            .role(Role::Status)
            .aria_label(format!("{title} {hint}"))
            .w(relative(0.2))
            .min_w_0()
            .justify_center()
            .gap_0()
            .px_3()
            .child(
                div()
                    .text_size(unit(11.))
                    .line_height(unit(15.))
                    .text_color(cx.theme().muted_foreground)
                    .truncate()
                    .child(title),
            )
            .child(
                div()
                    .text_xs()
                    .line_height(unit(17.))
                    .font_family(cx.theme().mono_font_family.clone())
                    .when(value == "—", |v| {
                        v.text_color(cx.theme().muted_foreground)
                    })
                    .when(ix == 0, |v| v.font_weight(FontWeight::SEMIBOLD))
                    .when(ix == 2 && s.dropped > 0, |v| {
                        v.text_color(cx.theme().warning)
                    })
                    .truncate()
                    .child(value.clone())
                    .id(("capture-value", ix))
                    .tooltip(move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(hint.clone()).build(w, cx)
                    }),
            );
        #[cfg(test)]
        let item = item.test_support();
        item
    }))
}
