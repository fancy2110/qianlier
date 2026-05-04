use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, Window, div,
};
use gpui_component::{
    ActiveTheme as _, Sizable, Size, h_flex,
    select::{Select, SelectEvent, SelectItem, SelectState},
    v_flex,
};
use settings::DaoSettings;

use crate::service::{NetworkMode, Service, device::DeviceInfo};

impl SelectItem for DeviceInfo {
    type Value = DeviceInfo;

    fn title(&self) -> SharedString {
        self.name.clone()
    }

    fn value(&self) -> &Self::Value {
        self
    }
}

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
            cx.new(|cx| SelectState::new(devices, None, window, cx).searchable(false));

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

        let dao_sub = cx.observe_global::<DaoSettings>(|_this: &mut ModePanel, cx| {
            cx.notify();
        });

        Self {
            focus_handle: cx.focus_handle(),
            device_select,
            filter_select,
            _subscriptions: vec![device_sub, dao_sub],
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }
}

impl Render for ModePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        let mode = DaoSettings::global(cx).network_mode;

        v_flex().child(match mode {
            NetworkMode::Pcap => div()
                .child(
                    h_flex().items_center().child(
                        Select::new(&self.device_select)
                            .border_0()
                            .appearance(false)
                            .with_size(Size::Medium)
                            .placeholder("Select a device...")
                            .title_prefix("Device: "),
                    ),
                )
                .into_any_element(),
            NetworkMode::Proxy => div()
                .child(
                    h_flex().items_center().child(
                        Select::new(&self.filter_select)
                            .border_0()
                            .appearance(false)
                            .with_size(Size::Medium)
                            .placeholder("Select a filter...")
                            .title_prefix("Filter: "),
                    ),
                )
                .into_any_element(),
            NetworkMode::Vpn => div()
                .child("VPN mode is not yet supported")
                .into_any_element(),
        })
    }
}
