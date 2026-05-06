use gpui::{
    div, App, AppContext as _, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement,
    Render, SharedString, Styled, Subscription, Window,
};
use gpui_component::{
    h_flex,
    select::{Select, SelectEvent, SelectItem, SelectState},
    v_flex, ActiveTheme as _, Sizable, Size,
};
use settings::DaoSettings;

use crate::service::{
    device::{DeviceEvent, DeviceInfo},
    NetworkMode, Service,
};

#[derive(Debug, Clone)]
struct FilterOption {
    key: String,
    label: String,
}

impl SelectItem for FilterOption {
    type Value = String;

    fn title(&self) -> SharedString {
        SharedString::from(self.label.clone())
    }

    fn value(&self) -> &Self::Value {
        &self.key
    }
}

pub(crate) struct ModePanel {
    focus_handle: FocusHandle,
    device_select: Entity<SelectState<Vec<DeviceInfo>>>,
    filter_select: Entity<SelectState<Vec<FilterOption>>>,
    cached_devices: Vec<DeviceInfo>,
    pending_devices: Option<Vec<DeviceInfo>>,
    _device_task: gpui::Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for ModePanel {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl ModePanel {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let devices = Service::global(cx).all_devices();

        let device_select =
            cx.new(|cx| SelectState::new(devices.clone(), None, window, cx).searchable(false));

        let filter_options = vec![
            FilterOption {
                key: "all".into(),
                label: "All Traffic".into(),
            },
            FilterOption {
                key: "host".into(),
                label: "Filter by Host".into(),
            },
            FilterOption {
                key: "url".into(),
                label: "Filter by URL".into(),
            },
        ];

        let filter_select =
            cx.new(|cx| SelectState::new(filter_options, None, window, cx).searchable(false));

        let device_sub = cx.subscribe(
            &device_select,
            |_this, _emitter, event: &SelectEvent<Vec<DeviceInfo>>, cx| {
                if let SelectEvent::Confirm(Some(device)) = event {
                    Service::global_mut(cx).set_target_device(Some(device.clone()));
                }
            },
        );

        let device_rx = Service::global(cx).observe_devices();

        let device_task = cx.spawn(
            async move |weak_self: gpui::WeakEntity<ModePanel>, cx: &mut gpui::AsyncApp| {
                let mut rx = device_rx;
                while let Ok(event) = rx.recv().await {
                    if let Some(this) = weak_self.upgrade() {
                        _ = this.update(
                            cx,
                            |this: &mut ModePanel, cx: &mut gpui::Context<ModePanel>| {
                                match &event {
                                    DeviceEvent::Added(dev) | DeviceEvent::Modified(dev) => {
                                        let key = dev.title().to_string();
                                        this.cached_devices.retain(|d| d.title() != key);
                                        this.cached_devices.push(dev.clone());
                                    }
                                    DeviceEvent::Removed(dev) => {
                                        let key = dev.title().to_string();
                                        this.cached_devices.retain(|d| d.title() != key);
                                    }
                                }
                                this.pending_devices = Some(this.cached_devices.clone());
                                cx.notify();
                            },
                        );
                    }
                }
            },
        );

        let dao_sub = cx.observe_global::<DaoSettings>(move |_this: &mut ModePanel, cx| {
            cx.notify();
        });

        Self {
            focus_handle: cx.focus_handle(),
            device_select,
            filter_select,
            cached_devices: devices.clone(),
            pending_devices: Some(devices),
            _device_task: device_task,
            _subscriptions: vec![device_sub, dao_sub],
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }
}

impl Render for ModePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        if let Some(devices) = self.pending_devices.take() {
            self.device_select.update(cx, |state, cx| {
                state.set_items(devices, window, cx);
            });
        }

        let mode = DaoSettings::global(cx).network_mode;

        match mode {
            NetworkMode::Proxy => h_flex()
                .items_center()
                .child(
                    Select::new(&self.filter_select)
                        .border_0()
                        .appearance(false)
                        .with_size(Size::Medium)
                        .placeholder("Select a filter...")
                        .title_prefix("Filter: "),
                )
                .into_any_element(),
            NetworkMode::Vpn => div()
                .child("VPN mode is not yet supported")
                .into_any_element(),
            NetworkMode::Pcap => h_flex()
                .items_center()
                .child(
                    Select::new(&self.device_select)
                        .border_0()
                        .appearance(false)
                        .with_size(Size::Medium)
                        .placeholder("Select a device...")
                        .title_prefix("Device: "),
                )
                .into_any_element(),
        }
    }
}
