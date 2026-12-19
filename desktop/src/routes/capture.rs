//! Device options belong to the window. The shared Inspector owns display
//! filtering, record identity, stop and clear.
use super::*;
use gpui_kit::component::{
    checkbox::Checkbox,
    label::Label,
    select::{Select, SelectEvent, SelectItem, SelectState},
};
use qianlier::{
    commands::capture::{self, SYSTEM_EXTENSION_DEVICE},
    model::traffic::RawTraffic,
};
use std::cell::Cell;

mod detail;
pub(crate) use detail::details;
// Keep the shared Inspector's renderer signature checked on standalone builds.
const _: fn(Arc<TrafficRecord>, u64, Locale) -> AnyElement = details;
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
    has_devices: bool,
}

#[derive(Default)]
pub(crate) struct State {
    controls: Option<Controls>,
    loading: bool,
    // Workspace::toggle takes &self. Close the gap before the first service
    // event, including the potentially long macOS authorization step.
    starting: Cell<bool>,
    error: Option<String>,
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
    #[cfg(test)]
    pub(crate) fn hold_enumeration(&mut self) {
        self.loading = true;
    }

    pub(crate) fn can_start(&self, cx: &App) -> bool {
        !self.loading
            && !self.starting.get()
            && self.controls.as_ref().is_some_and(|c| {
                c.has_devices
                    && c.selected(cx).is_some_and(|name| {
                        name != SYSTEM_EXTENSION_DEVICE || !c.extension_unavailable
                    })
            })
    }

    fn load(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        let state = &mut s.pages.capture;
        if state.loading
            || state.starting.get()
            || (busy(&s.status) && state.controls.as_ref().is_some_and(|c| c.has_devices))
        {
            return;
        }
        state.loading = true;
        state.error = None;
        cx.notify();
        let backend = s.backend.clone();
        s.run(
            w,
            cx,
            async move {
                let result = capture::list_devices(&backend.state)
                    .await
                    .and_then(|values| {
                        values
                            .into_iter()
                            .map(|v| serde_json::from_value(v).map_err(|e| e.to_string()))
                            .collect()
                    });
                Ok(result)
            },
            |s, result, w, cx| s.pages.capture.loaded(result, w, cx),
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
            controls.has_devices = devices.iter().any(|d| !d.disabled());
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

    fn controls(&self, s: &Workspace, cx: &mut Cx) -> AnyElement {
        let Some(c) = &self.controls else {
            return div().into_any_element();
        };
        let locked = self.loading || self.starting.get() || busy(&s.status);
        let system = c.selected(cx) == Some(SYSTEM_EXTENSION_DEVICE);
        let mut bar = h_flex()
            .gap_2()
            .px_2()
            .pt_2()
            .text_xs()
            .child(s.t("Interface", "抓包接口"))
            .child(
                // Kit's Select fills its parent, regardless of the width on
                // the inner trigger. Give it a bounded slot in this row.
                div().w(rems(11.)).h_6().flex_shrink_0().child(
                    Select::new(&c.device)
                        .id("capture-interface")
                        .small()
                        .menu_width(rems(24.))
                        .accessibility_label(s.t("Capture interface", "抓包接口"))
                        .placeholder(s.t("Select interface", "选择接口"))
                        .disabled(locked || !c.has_devices),
                ),
            )
            .child(
                button("capture-refresh", s.t("Refresh", "刷新"))
                    .loading(self.loading)
                    .disabled(locked)
                    .on_click(cx.listener(|s, _, w, cx| Self::load(s, w, cx))),
            );
        if system {
            bar = bar.child(div().flex_1().min_w_0().child(if c.extension_enabled {
                s.t(
                    "System filter enabled · No BPF",
                    "系统过滤器已启用 · 不支持 BPF",
                )
            } else {
                s.t(
                    "Start requests extension and filter approval. BPF is unavailable.",
                    "启动时需授权系统扩展和过滤器。不支持 BPF。",
                )
            }));
        } else {
            bar = bar
                .child(s.t("Capture BPF", "抓包 BPF"))
                .child(
                    div().flex_1().min_w_24().child(
                        Input::new(&c.bpf)
                            .id("capture-bpf")
                            .small()
                            .disabled(locked),
                    ),
                )
                .child(
                    Checkbox::new("capture-promiscuous")
                        .small()
                        .checked(c.promiscuous)
                        .label(s.t("Promiscuous", "混杂模式"))
                        .disabled(locked)
                        .on_change(cx.listener(|s, value, _, cx| {
                            if let Some(c) = &mut s.pages.capture.controls {
                                c.promiscuous = *value;
                                cx.notify();
                            }
                        })),
                );
        }
        let mut messages = v_flex().text_xs().px_2();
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
        if !self.loading && !c.has_devices && self.error.is_none() {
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
                has_devices: false,
            });
        }
        Self::load(s, w, cx);
    }

    fn render(&self, s: &Workspace, w: &mut Window, cx: &mut Cx) -> AnyElement {
        v_flex()
            .size_full()
            .child(self.controls(s, cx))
            .when(self.starting.get(), |v| {
                v.child(
                    div()
                        .px_2()
                        .text_xs()
                        .child(s.t("Starting capture…", "正在启动抓包…")),
                )
            })
            .when_some(
                self.error.as_ref().filter(|_| !self.starting.get()),
                |v, error| {
                    v.child(
                        div()
                            .px_2()
                            .text_xs()
                            .text_color(cx.theme().danger)
                            .child(error.clone()),
                    )
                },
            )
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
            page.starting.set(false);
            page.error = result.err();
            s.settings = settings;
            if let Some(error) = &page.error {
                w.push_notification(error.clone(), cx);
            } else {
                if system && let Some(c) = &mut page.controls {
                    c.extension_enabled = true;
                }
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
