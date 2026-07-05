use gpui::*;
use gpui_component::{Root, Theme, ThemeMode, v_flex};

use crate::{
    model::traffic::TrafficStore,
    service::NetworkMode,
    title_bar::{AppTitleBar, TitleBarEvent},
    ui::{
        content::{pcap_panel::PcapPanel, vpn_panel::VpnPanel},
        proxy_panel::ProxyPanel,
        status_bar::StatusBar,
        toolbar::ToolBar,
    },
};

/// App主页 — 根据模式切换三个独立面板。
pub struct Home {
    title_bar: Entity<AppTitleBar>,
    toolbar: Entity<ToolBar>,
    proxy_panel: Entity<ProxyPanel>,
    pcap_panel: Entity<PcapPanel>,
    vpn_panel: Entity<VpnPanel>,
    status_bar: Entity<StatusBar>,
    pub focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Home {
    pub fn new(
        title: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title_bar = cx.new(|cx| AppTitleBar::new(title, window, cx));
        let toolbar = cx.new(|cx| ToolBar::new(window, cx));
        let status_bar = StatusBar::view(window, cx);

        let proxy_panel = ProxyPanel::view(window, cx);
        let pcap_panel = PcapPanel::view(window, cx);
        let vpn_panel = VpnPanel::view(window, cx);

        let toolbar_sub = cx.subscribe(
            &toolbar,
            |_: &mut Home, _, event: &crate::ui::toolbar::ToolBarEvent, cx| {
                if matches!(event, crate::ui::toolbar::ToolBarEvent::ModeChanged(_)) {
                    cx.notify();
                }
            },
        );

        // TitleBar events: Context derefs to &mut App, so we can call App-level APIs directly
        let title_bar_sub = cx.subscribe(
            &title_bar,
            |_: &mut Home, _, event: &TitleBarEvent, cx| match event {
                TitleBarEvent::OpenSettings | TitleBarEvent::OpenHelp => {
                    crate::open_settings_editor(cx);
                }
                TitleBarEvent::ToggleTheme => {
                    let current = Theme::global(cx).mode;
                    let new_mode = match current {
                        ThemeMode::Dark => ThemeMode::Light,
                        ThemeMode::Light => ThemeMode::Dark,
                    };
                    Theme::change(new_mode, None, cx);
                }
            },
        );

        Self {
            title_bar,
            toolbar,
            proxy_panel,
            pcap_panel,
            vpn_panel,
            status_bar,
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![toolbar_sub, title_bar_sub],
        }
    }

    fn active_panel_element(&self, cx: &App) -> gpui::AnyElement {
        let mode = TrafficStore::global(cx).mode;
        match mode {
            NetworkMode::Pcap => self.pcap_panel.clone().into_any_element(),
            NetworkMode::Vpn => self.vpn_panel.clone().into_any_element(),
            NetworkMode::Proxy => self.proxy_panel.clone().into_any_element(),
        }
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            v_flex()
                .size_full()
                .child(self.title_bar.clone())
                .child(self.toolbar.clone())
                .child(
                    v_flex()
                        .h_full()
                        .child(
                            div()
                                .track_focus(&self.focus_handle)
                                .flex_1()
                                .overflow_hidden()
                                .child(self.active_panel_element(cx)),
                        )
                        .child(self.status_bar.clone()),
                )
                .children(Root::render_sheet_layer(window, cx))
                .children(Root::render_dialog_layer(window, cx))
                .children(Root::render_notification_layer(window, cx)),
        )
    }
}
