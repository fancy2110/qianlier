//panel for show and control the available devices and which device should be connected
#![feature(iter_collect_into)]

use gpui::{
    Action, App, AppContext, Context, Div, Edges, Entity, FocusHandle, Focusable,
    InteractiveElement, ParentElement, Render, SharedString, Styled, Window, div, px,
};
use gpui_component::{
    ActiveTheme, ContextModal, Disableable, Icon, IconName, IndexPath, Selectable, Sizable,
    StyledExt,
    button::{Button, ButtonVariants, DropdownButton},
    dropdown::{Dropdown, DropdownState},
    h_flex,
    popup_menu::PopupMenuItem,
    v_flex,
};

use crate::service::{Service, device::DeviceInfo};

pub(crate) struct DevicePanel {
    focus_handle: FocusHandle,
    is_expanded: bool, //
    state: Entity<DropdownState<Vec<DeviceInfo>>>,
    selected: Option<usize>,
}

impl Focusable for DevicePanel {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl DevicePanel {
    pub(crate) fn new(window: &mut Window, cx: &mut App) -> Self {
        let focus_handle = cx.focus_handle();
        let service = Service::global(cx);
        let devices = service.all_devices();

        let state =
            cx.new(|cx| DropdownState::new(devices, Some(IndexPath::default()), window, cx));
        Self {
            focus_handle,
            is_expanded: false,
            selected: None,
            state,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn on_device_selected(&mut self, a: &usize, window: &mut Window, cx: &mut Context<Self>) {
        window.push_notification(format!("index:{}", a), cx);
        cx.notify();
    }
}

impl Render for DevicePanel {
    fn render(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let view = cx.entity();
        div().child(
            Dropdown::new(&self.state)
                .rounded_none()
                .title_prefix("Active:")
                .small()
                .empty(
                    h_flex()
                        .h_24()
                        .justify_center()
                        .text_color(cx.theme().muted_foreground)
                        .child("No Data"),
                ),
        )
    }
}
