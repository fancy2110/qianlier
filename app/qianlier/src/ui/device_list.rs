//panel for show and control the available devices and which device should be connected
#![feature(iter_collect_into)]

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, Render, Window, div,
};


use crate::service::Service;

pub(crate) struct DevicePanel {
    focus_handle: FocusHandle,
    is_expanded: bool, //
    // state: Entity<DropdownState<Vec<DeviceInfo>>>,
    selected: Option<usize>,
}

impl Focusable for DevicePanel {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl DevicePanel {
    pub(crate) fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let service = Service::global(cx);
        let _devices = service.all_devices();

        // let state =
        //     cx.new(|cx| DropdownState::new(devices, Some(IndexPath::default()), window, cx));

        // cx.subscribe_in(&state, window, Self::on_dropdown_event)
        //     .detach();

        Self {
            focus_handle,
            is_expanded: false,
            selected: None,
            // state,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    // fn on_dropdown_event(
    //     &mut self,
    //     _: &Entity<DropdownState<Vec<DeviceInfo>>>,
    //     event: &DropdownEvent<Vec<DeviceInfo>>,
    //     window: &mut Window,
    //     _cx: &mut Context<Self>,
    // ) {
    //     match event {
    //         DropdownEvent::Confirm(value) => {
    //             println!("Selected country: {:?}", value);
    //             let service: &mut Service = Service::global_mut(_cx);
    //             service.set_target_device(value.clone());

    //             if let Some(info) = value {
    //                 window.push_notification(format!("index:{}", info.name), _cx);
    //             }
    //         }
    //     }
    // }
}

impl Render for DevicePanel {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let _view = cx.entity();
        div()
        // .child(

        // Button::
        // Dropdown::new(&self.state)
        //     .rounded_none()
        //     .title_prefix("Active:")
        //     .small()
        //     .empty(
        //         h_flex()
        //             .h_24()
        //             .justify_center()
        //             .text_color(cx.theme().muted_foreground)
        //             .child("No Data"),
        //     ),
        // )
    }
}
