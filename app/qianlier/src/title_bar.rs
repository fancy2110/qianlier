use std::rc::Rc;

use gpui::{
    div, px, Action, AnyElement, App, AppContext, ClickEvent, Context, Corner, Entity,
    EventEmitter, FocusHandle, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Window,
};
use gpui_component::{
    badge::Badge,
    button::{Button, ButtonVariants as _, DropdownButton},
    h_flex,
    scroll::ScrollbarShow,
    switch::Switch,
    ActiveTheme as _, PixelsExt, Sizable as _, Theme, TitleBar, WindowExt,
};
use icons::IconName;
use serde::Deserialize;
use settings::DaoSettings;

use crate::{
    app_menus,
    model::traffic::TrafficStore,
    service::{NetworkMode, Service},
    AppState, SelectFont, SelectRadius, SelectScrollbarShow,
};

#[derive(Action, Clone, PartialEq, Eq, Deserialize)]
#[action(namespace = story, no_json)]
pub struct SelectNetworkMode(NetworkMode);

pub struct AppTitleBar {
    font_size_selector: Entity<FontSizeSelector>,
    service_switch: Entity<ServiceSwitch>,
    network_mode_selector: Entity<NetworkModeSelector>,
    breakpoint_switch: Entity<BreakpointSwitch>,
    no_cache_switch: Entity<NoCacheSwitch>,
    throttle_switch: Entity<ThrottleSwitch>,
    ssl_indicator: Entity<SslIndicator>,
    _subscriptions: Vec<Subscription>,
}

use rust_i18n::t;

impl AppTitleBar {
    pub fn new(
        title: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let font_size_selector = cx.new(|cx| FontSizeSelector::new(window, cx));
        let service_switch = cx.new(|cx| ServiceSwitch::new(window, cx));
        let network_mode_selector = cx.new(|cx| NetworkModeSelector::new(window, cx));
        let breakpoint_switch = cx.new(|cx| BreakpointSwitch::new(window, cx));
        let no_cache_switch = cx.new(|cx| NoCacheSwitch::new(window, cx));
        let throttle_switch = cx.new(|cx| ThrottleSwitch::new(window, cx));
        let ssl_indicator = cx.new(|cx| SslIndicator::new(window, cx));

        Self {
            font_size_selector,
            service_switch,
            network_mode_selector,
            breakpoint_switch,
            no_cache_switch,
            throttle_switch,
            ssl_indicator,
            _subscriptions: vec![],
        }
    }

    pub fn child<F, E>(mut self, f: F) -> Self
    where
        E: IntoElement,
        F: Fn(&mut Window, &mut App) -> E + 'static,
    {
        self
    }
}

impl Render for AppTitleBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notifications_count = window.notifications(cx).len();

        TitleBar::new()
            .child(div().flex().items_center().child("Qianlier"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .px_2()
                    .gap_2()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(self.service_switch.clone())
                    .child(self.breakpoint_switch.clone())
                    .child(self.no_cache_switch.clone())
                    .child(self.throttle_switch.clone())
                    .child(self.ssl_indicator.clone())
                    .child(self.network_mode_selector.clone())
                    .child(self.font_size_selector.clone())
                    .child(
                        Button::new("clear-btn")
                            .small()
                            .ghost()
                            .compact()
                            .icon(IconName::Trash)
                            .on_click(cx.listener(|_, _, _, cx| {
                                TrafficStore::global_mut(cx).clear();
                                cx.notify();
                            })),
                    )
                    .child(
                        div().relative().child(
                            Badge::new().count(notifications_count).max(99).child(
                                Button::new("bell")
                                    .small()
                                    .ghost()
                                    .compact()
                                    .icon(IconName::Bell),
                            ),
                        ),
                    ),
            )
    }
}

struct BreakpointSwitch {
    focus_handle: FocusHandle,
}

impl BreakpointSwitch {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Render for BreakpointSwitch {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = DaoSettings::global(cx).breakpoints_enabled;
        let focus_handle = self.focus_handle.clone();

        h_flex()
            .id("breakpoint-switch")
            .track_focus(&focus_handle)
            .items_center()
            .gap_0()
            .child(
                Switch::new("bp-switch")
                    .checked(enabled)
                    .on_click(cx.listener(move |_, checked, _, cx| {
                        DaoSettings::global_mut(cx).breakpoints_enabled = *checked;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .text_xs()
                    .ml_1()
                    .text_color(cx.theme().muted_foreground)
                    .child("BP"),
            )
    }
}

struct NoCacheSwitch {
    focus_handle: FocusHandle,
}

impl NoCacheSwitch {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Render for NoCacheSwitch {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = DaoSettings::global(cx).no_cache_enabled;
        let focus_handle = self.focus_handle.clone();

        h_flex()
            .id("no-cache-switch")
            .track_focus(&focus_handle)
            .items_center()
            .gap_0()
            .child(
                Switch::new("nc-switch")
                    .checked(enabled)
                    .on_click(cx.listener(move |_, checked, _, cx| {
                        DaoSettings::global_mut(cx).no_cache_enabled = *checked;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .text_xs()
                    .ml_1()
                    .text_color(cx.theme().muted_foreground)
                    .child("NC"),
            )
    }
}

struct ThrottleSwitch {
    focus_handle: FocusHandle,
}

impl ThrottleSwitch {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Render for ThrottleSwitch {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = DaoSettings::global(cx).throttle_enabled;
        let focus_handle = self.focus_handle.clone();
        h_flex()
            .id("throttle-switch")
            .track_focus(&focus_handle)
            .items_center()
            .gap_0()
            .child(
                Switch::new("th-switch")
                    .checked(enabled)
                    .on_click(cx.listener(move |_, checked, _, cx| {
                        DaoSettings::global_mut(cx).throttle_enabled = *checked;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .text_xs()
                    .ml_1()
                    .text_color(cx.theme().muted_foreground)
                    .child("Throttle"),
            )
    }
}

struct SslIndicator {
    focus_handle: FocusHandle,
}

impl SslIndicator {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Render for SslIndicator {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = DaoSettings::global(cx).ssl_proxying_enabled;
        let focus_handle = self.focus_handle.clone();
        h_flex()
            .id("ssl-indicator")
            .track_focus(&focus_handle)
            .items_center()
            .gap_0()
            .child(
                Switch::new("ssl-switch")
                    .checked(enabled)
                    .on_click(cx.listener(move |_, checked, _, cx| {
                        DaoSettings::global_mut(cx).ssl_proxying_enabled = *checked;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .text_xs()
                    .ml_1()
                    .text_color(cx.theme().muted_foreground)
                    .child("SSL"),
            )
    }
}

struct ServiceSwitch {
    focus_handle: FocusHandle,
}

impl ServiceSwitch {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Render for ServiceSwitch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let service = Service::global(cx);

        let focus_handle = self.focus_handle.clone();
        let is_service_active = service.is_active;

        h_flex()
            .id("service_switch_container")
            .track_focus(&focus_handle)
            .items_center()
            .gap_0()
            .child(
                Switch::new("service-switch")
                    .checked(is_service_active)
                    .on_click(cx.listener(move |_, checked, _, cx| {
                        if *checked {
                            Service::connect(cx);
                        } else {
                            Service::disconnect(cx);
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .text_xs()
                    .ml_1()
                    .text_color(cx.theme().muted_foreground)
                    .child("Record"),
            )
    }
}

struct FontSizeSelector {
    focus_handle: FocusHandle,
}

impl FontSizeSelector {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
        }
    }

    fn on_select_font(
        &mut self,
        font_size: &SelectFont,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Theme::global_mut(cx).font_size = px(font_size.0 as f32);
        window.refresh();
    }

    fn on_select_radius(
        &mut self,
        radius: &SelectRadius,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Theme::global_mut(cx).radius = px(radius.0 as f32);
        window.refresh();
    }

    fn on_select_scrollbar_show(
        &mut self,
        show: &SelectScrollbarShow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Theme::global_mut(cx).scrollbar_show = show.0;
        window.refresh();
    }
}

impl Render for FontSizeSelector {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus_handle = self.focus_handle.clone();
        let font_size = cx.theme().font_size.as_f32() as i32;
        let radius = cx.theme().radius.as_f32() as i32;
        let scroll_show = cx.theme().scrollbar_show;

        div()
            .id("font-size-selector")
            .track_focus(&focus_handle)
            .on_action(cx.listener(Self::on_select_font))
            .on_action(cx.listener(Self::on_select_radius))
            .on_action(cx.listener(Self::on_select_scrollbar_show))
            .child(
                DropdownButton::new("btn")
                    .small()
                    .ghost()
                    .button(Button::new("btn1").icon(IconName::Settings2))
                    .dropdown_menu_with_anchor(Corner::TopRight, move |this, _, _| {
                        this.scrollable(true)
                            .max_h(px(480.))
                            .label("Font Size")
                            .menu_with_check("Large", font_size == 18, Box::new(SelectFont(18)))
                            .menu_with_check(
                                "Medium (default)",
                                font_size == 16,
                                Box::new(SelectFont(16)),
                            )
                            .menu_with_check("Small", font_size == 14, Box::new(SelectFont(14)))
                            .separator()
                            .label("Border Radius")
                            .menu_with_check("8px", radius == 8, Box::new(SelectRadius(8)))
                            .menu_with_check(
                                "6px (default)",
                                radius == 6,
                                Box::new(SelectRadius(6)),
                            )
                            .menu_with_check("4px", radius == 4, Box::new(SelectRadius(4)))
                            .menu_with_check("0px", radius == 0, Box::new(SelectRadius(0)))
                            .separator()
                            .label("Scrollbar")
                            .menu_with_check(
                                "Scrolling to show",
                                scroll_show == ScrollbarShow::Scrolling,
                                Box::new(SelectScrollbarShow(ScrollbarShow::Scrolling)),
                            )
                            .menu_with_check(
                                "Hover to show",
                                scroll_show == ScrollbarShow::Hover,
                                Box::new(SelectScrollbarShow(ScrollbarShow::Hover)),
                            )
                            .menu_with_check(
                                "Always show",
                                scroll_show == ScrollbarShow::Always,
                                Box::new(SelectScrollbarShow(ScrollbarShow::Always)),
                            )
                    }),
            )
    }
}

struct NetworkModeSelector {
    focus_handle: FocusHandle,
}

impl NetworkModeSelector {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
        }
    }

    fn on_select_mode(
        &mut self,
        mode: &SelectNetworkMode,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        DaoSettings::global_mut(cx).network_mode = mode.0;
        cx.notify();
    }
}

impl Render for NetworkModeSelector {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus_handle = self.focus_handle.clone();
        let current_mode = DaoSettings::global(cx).network_mode;

        let mode_label = current_mode.label();
        let icon = match current_mode {
            NetworkMode::Pcap => IconName::Telescope,
            NetworkMode::Proxy => IconName::Globe,
            NetworkMode::Vpn => IconName::ChevronsLeftRightEllipsis,
        };

        div()
            .id("network-mode-selector")
            .track_focus(&focus_handle)
            .on_action(cx.listener(Self::on_select_mode))
            .child(
                DropdownButton::new("mode-btn")
                    .small()
                    .ghost()
                    .button(Button::new("mode-btn-inner").icon(icon).label(mode_label))
                    .dropdown_menu_with_anchor(Corner::TopRight, move |this, _, _| {
                        this.menu_with_check(
                            NetworkMode::Pcap.label(),
                            current_mode == NetworkMode::Pcap,
                            Box::new(SelectNetworkMode(NetworkMode::Pcap)),
                        )
                        .menu_with_check(
                            NetworkMode::Proxy.label(),
                            current_mode == NetworkMode::Proxy,
                            Box::new(SelectNetworkMode(NetworkMode::Proxy)),
                        )
                        .menu_with_check(
                            NetworkMode::Vpn.label(),
                            current_mode == NetworkMode::Vpn,
                            Box::new(SelectNetworkMode(NetworkMode::Vpn)),
                        )
                    }),
            )
    }
}
