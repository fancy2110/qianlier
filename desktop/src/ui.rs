//! Workbench geometry follows the 16-unit rem grid in the original shell.
//! Kit owns focus, keyboard activation, disabled states and overlay dismissal.
use super::*;
pub(crate) use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{
    Icon, TitleBar,
    menu::{DropdownMenu, PopupMenu},
};
use std::rc::Rc;

pub(crate) fn unit(n: f32) -> Rems {
    rems(n / 16.)
}

pub(crate) fn toolbar(cx: &App) -> Div {
    h_flex()
        .h_11()
        .px_3()
        .gap_2()
        .flex_shrink_0()
        .bg(cx.theme().background)
        .text_xs()
        .border_b_1()
        .border_color(cx.theme().border)
}

// Debug builds of RustEmbed can need filesystem access. Embed workbench
// glyphs directly as well so a sandboxed host can paint its first frame.
gpui_kit::assets::icon_assets!(
    WorkbenchIcons,
    [
        X,
        Github,
        CircleAlert,
        Wifi,
        EthernetPort,
        Plug,
        Pencil,
        Plus,
        Undo2,
        Clock,
        Check,
        Ellipsis,
        Moon,
        Sun,
        RefreshCw,
        Shield,
        Search,
        Copy,
        Trash,
        Upload,
        Activity,
        ArrowLeftRight,
        CirclePause,
        CodeXml,
        Network,
        List,
        ListTree,
        ChevronRight,
        ChevronDown,
        ChevronUp,
        ChevronLeft,
        Smartphone,
        Maximize,
        Minimize,
        ArrowLeft,
        ArrowRight,
        Lock,
        LockOpen,
        RotateCw,
        Terminal,
        FileDown,
        SlidersHorizontal,
        Binary,
        Clipboard,
        Inbox,
        ScanSearch,
        Star,
        Globe,
        Settings,
        ArrowUp,
    ]
);

pub(crate) fn icon(glyph: Glyph) -> Icon {
    match WorkbenchIcons.load(&glyph.path()) {
        Ok(Some(svg)) => Icon::default().data(&svg),
        Ok(None) => Icon::new(glyph),
        Err(error) => {
            eprintln!("Could not load icon {glyph:?}: {error}");
            Icon::new(glyph)
        }
    }
    .size(unit(14.))
}

pub(crate) fn icon_button(
    id: impl Into<ElementId>,
    glyph: Glyph,
    label: impl Into<SharedString>,
) -> Button {
    let label = label.into();
    Button::new(id)
        .ghost()
        .size_8()
        .icon(icon(glyph).size_4())
        .tooltip_show_delay(Duration::from_millis(420))
        .accessibility_label(label.clone())
        .tooltip(label)
}

// Install both palettes together so appearance changes share the same roles.
// Keep the trigger in the window's focus chain across menu rebuilds. Kit returns
// focus to the action context on Escape unless an item already moved it.
pub(super) struct MenuFocus {
    pub sessions: FocusHandle,
    pub request: FocusHandle,
    pub format: FocusHandle,
    pub service: FocusHandle,
    pub system_proxy: FocusHandle,
    pub run: FocusHandle,
    pub proxy_error: FocusHandle,
    pub clear: FocusHandle,
    pub cancel: FocusHandle,
    pub dialog: FocusHandle,
    pub filter: FocusHandle,
    pub device: FocusHandle,
    pub edit_plan: FocusHandle,
    pub service_list: FocusHandle,
    pub rule: FocusHandle,
}
impl MenuFocus {
    pub(super) fn new(cx: &App) -> Self {
        let trigger = || cx.focus_handle().tab_stop(true);
        Self {
            sessions: trigger(),
            request: trigger(),
            format: trigger(),
            service: trigger(),
            system_proxy: trigger(),
            run: trigger(),
            proxy_error: trigger(),
            clear: trigger(),
            cancel: trigger(),
            dialog: cx.focus_handle(),
            filter: trigger(),
            device: trigger(),
            edit_plan: trigger(),
            service_list: cx.focus_handle(),
            rule: trigger(),
        }
    }
}
pub(crate) fn dropdown(
    trigger: Button,
    focus: &FocusHandle,
    build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
) -> impl IntoElement + 'static {
    let target = focus.clone();
    trigger
        .track_focus(focus)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, w, cx| {
            build(menu.action_context(target.clone()), w, cx)
        })
}

pub(super) fn install(cx: &mut App) {
    Theme::update(cx, |theme| {
        for config in [&mut theme.light_theme, &mut theme.dark_theme] {
            let config = Rc::make_mut(config);
            config.radius = Some(4);
            config.radius_lg = Some(9);
            config.shadow = Some(false);
            let dark = config.mode.is_dark();
            let c = &mut config.colors;
            let color = |light: &'static str, night: &'static str| {
                Some(SharedString::from(if dark { night } else { light }))
            };
            c.sidebar = color("#f4f7fb", "#10151d");
            c.background = color("#ffffff", "#161c24");
            c.muted = color("#eaf0f6", "#202935");
            c.foreground = color("#162337", "#ecf2fa");
            c.muted_foreground = color("#4d617b", "#adc1d9");
            c.border = color("#d9e2ed", "#303e50");
            c.primary = color("#1267be", "#79baff");
            c.primary_foreground = color("#ffffff", "#08213b");
            // Kit halves the track opacity when disabled, leaving the thumb opaque.
            c.switch = color("#68788e", "#8190a4");
            c.switch_thumb = color("#ffffff", "#ffffff");
            c.success = color("#137d41", "#56c37a");
            c.warning = color("#9d6810", "#eaaf49");
            c.danger = color("#be292d", "#f6635e");
            c.info = color("#0d579e", "#a4d2ff");
            c.chart_5 = color("#764eaf", "#b191ea");
            // Kit clamps active row backgrounds to 20% alpha. Use the full tint.
            c.list_active = c.primary.clone();
            c.list_hover = c.muted.clone();
            c.accent = color("#ddecff", "#203e5f");
            c.accent_foreground = c.foreground.clone();
            c.secondary_foreground = c.foreground.clone();
            c.secondary_active = c.accent.clone();
            c.sidebar_foreground = c.muted_foreground.clone();
            c.sidebar_accent = c.accent.clone();
            c.sidebar_accent_foreground = c.info.clone();
            c.popover = c.background.clone();
            c.popover_foreground = c.foreground.clone();
            c.tab_bar = c.background.clone();
            c.tab_foreground = c.muted_foreground.clone();
            c.tab_active_foreground = c.foreground.clone();
            c.ring = c.primary.clone();
            c.drag_border = c.primary.clone();
            c.input = color("#8190a2", "#657994");
            c.button = c.sidebar.clone();
            c.button_foreground = c.foreground.clone();
            c.button_hover = c.muted.clone();
            c.button_active = c.accent.clone();
            c.button_primary = c.primary.clone();
            c.button_primary_hover = color("#1259a4", "#9bccff");
            c.button_primary_active = color("#104987", "#5aa4f4");
            c.button_primary_foreground = c.primary_foreground.clone();
        }
        let config = if theme.is_dark() {
            &theme.dark_theme
        } else {
            &theme.light_theme
        }
        .clone();
        theme.apply_config(&config);
    });
}

// Same view box and optical center for both actions.
const PLAY: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6.5 3.5Q6.5 2 8 2.8L22 11Q23.5 12 22 13L8 21.2Q6.5 22 6.5 20.5Z"/></svg>"#;
const STOP: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="3" y="3" width="18" height="18" rx="2.5"/></svg>"#;

impl Workspace {
    pub(crate) fn run_button(&self, w: &mut Window, cx: &mut Cx) -> Button {
        use gpui_kit::base::motion::{Transition, transition};
        use gpui_kit::component::Colorize;

        // Completion can trail the terminal status. Keep the requested action
        // until both have arrived so a late completion never reverses the hint.
        let stop = match self.proxy_pending {
            Some(action) => action == RunAction::Stop,
            None => {
                !self.pages.capture.is_starting()
                    && matches!(self.status.as_str(), "Running" | "Stopping")
            }
        };
        let busy = self.transitioning()
            || self.proxy_pending.is_some()
            || self.pages.capture.is_starting();
        let label = match (stop, busy) {
            (false, true) => self.t("Starting…", "正在启动…"),
            (true, true) => self.t("Stopping…", "正在停止…"),
            (true, false) => self.t("Stop", "停止"),
            (false, false) => self.t("Start", "开始"),
        };
        let disabled = !self.can_toggle(cx);
        let motion = Transition::new(Duration::from_millis(140));
        let progress = transition("run-action", f32::from(stop), motion.clone(), w, cx);
        let opacity = transition(
            "run-enabled",
            if disabled { 0.62 } else { 1.0 },
            motion,
            w,
            cx,
        );
        let tint = cx
            .theme()
            .foreground
            .mix_oklab(cx.theme().primary, progress);
        let shortcut = if stop { "⌘." } else { "⌘↩" };
        let hint = if self.stop_blocked() {
            self.t(
                "Restore system proxy settings before stopping",
                "停止前请先恢复系统代理设置",
            )
        } else {
            label
        };
        let mark = |data, alpha| {
            Icon::default()
                .data(data)
                .size_5()
                .absolute()
                .opacity(alpha)
        };
        let slot = h_flex()
            .id("run-slot")
            .relative()
            .size_6()
            .flex_shrink_0()
            .justify_center()
            .child(mark(PLAY, 1.0 - progress))
            .child(mark(STOP, progress));
        #[cfg(test)]
        let slot = gpui_kit::test::TestSupportExt::test_support(slot);
        Button::new("run")
            .track_focus(&self.menu_focus.run)
            .custom(
                ButtonCustomVariant::new(cx)
                    .foreground(tint)
                    .hover(cx.theme().muted)
                    .active(cx.theme().border),
            )
            .size_8()
            .p_0()
            .text_color(tint)
            .opacity(opacity)
            .child(slot)
            .accessibility_label(label)
            .tooltip(format!("{hint} · {shortcut}"))
            .disabled(disabled)
            .on_click(cx.listener(|s, _, w, cx| s.toggle(w, cx)))
    }

    pub(super) fn title(&self, w: &mut Window, cx: &mut Cx) -> TitleBar {
        let dark = cx.theme().is_dark();
        let proxy = self.route == Route::Proxy;
        let compact = w.viewport_size().width < w.rem_size() * 45.;
        let route = ROUTES
            .iter()
            .find(|(route, ..)| *route == self.route)
            .map(|(route, en, zh)| match route {
                Route::Proxy => self.t(en, "代理"),
                Route::Capture => self.t(en, "抓包"),
                _ => self.t(en, zh),
            })
            .unwrap_or("VPN");
        let lang = self.t("切换到中文", "Switch to English");
        TitleBar::new()
            .h(unit(
                if short_window(w) || w.viewport_size().width < w.rem_size() * 45. {
                    38.
                } else {
                    44.
                },
            ))
            .pr_3()
            .when(compact, |v| v.pr_2())
            .bg(cx.theme().sidebar)
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_1()
                    .text_size(unit(13.))
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Qianlier"),
                    )
                    .when(!proxy, |v| {
                        v.child(
                            div()
                                .truncate()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("· {route}")),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap_1()
                    .when(compact, |v| v.gap_0p5())
                    .flex_shrink_0()
                    .when(
                        self.route == Route::Capture && self.packet_detail_only(w),
                        |v| v.child(self.run_button(w, cx)),
                    )
                    .when(proxy && !self.replaying(), |v| {
                        v.child(self.system_button(w, cx))
                            .child(self.run_button(w, cx))
                            .child(div().w_px().mx_1().h_5().bg(cx.theme().border))
                    })
                    .when(!self.replaying(), |v| {
                        v.child(
                            icon_button("github", Glyph::Github, "GitHub · fancy2110/qianlier")
                                .cursor_pointer()
                                .on_click(|_, _, cx| {
                                    cx.open_url("https://github.com/fancy2110/qianlier")
                                }),
                        )
                    })
                    .child(
                        button("locale", self.t("中", "EN"))
                            .size_8()
                            .px_0()
                            .accessibility_label(lang)
                            .tooltip(lang)
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.chinese = !s.chinese;
                                s.sync_replay_locale(cx);
                                s.save_appearance(w, cx);
                                s.sync_query_hint(w, cx);
                                if s.route == Route::Proxy {
                                    s.refresh_detail_locale(w, cx);
                                }
                                cx.emit(WorkspaceEvent::LocaleChanged(s.locale()));
                                cx.notify();
                            })),
                    )
                    .child(
                        icon_button(
                            "theme",
                            if dark { Glyph::Sun } else { Glyph::Moon },
                            if dark {
                                self.t("Light mode", "切换到浅色模式")
                            } else {
                                self.t("Dark mode", "切换到深色模式")
                            },
                        )
                        .on_click(cx.listener(|s, _, w, cx| {
                            Theme::change(
                                if cx.theme().is_dark() {
                                    ThemeMode::Light
                                } else {
                                    ThemeMode::Dark
                                },
                                Some(w),
                                cx,
                            );
                            s.save_appearance(w, cx);
                        })),
                    ),
            )
    }

    pub(super) fn rail(&self, w: &Window, cx: &Cx) -> Div {
        let short = short_window(w);
        let narrow = w.viewport_size().width < w.rem_size() * 45.;
        let mut rail = v_flex()
            .w(unit(if narrow { 44. } else { 52. }))
            .flex_shrink_0()
            .items_center()
            .py(if short { unit(4.) } else { unit(8.) })
            .gap_0p5()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border);
        for (route, id, zh) in ROUTES {
            let label = self.t(id, zh);
            let active =
                route == self.route || (route == Route::Devices && self.route == Route::Vpn);
            if route == Route::Settings {
                rail = rail.child(div().flex_1());
            }
            rail = rail.child(
                Button::new(id)
                    .ghost()
                    .small()
                    .child(icon(nav_glyph(route)).size(unit(18.)))
                    .accessibility_label(label)
                    .tooltip(label)
                    .selected(active)
                    .toggled(active)
                    .w(unit(if narrow { 32. } else { 40. }))
                    .h(unit(if short || narrow { 32. } else { 40. }))
                    .rounded(cx.theme().radius)
                    .text_color(cx.theme().sidebar_foreground)
                    .when(active, |b| {
                        b.bg(cx.theme().sidebar_accent)
                            .border_l(unit(3.))
                            .border_color(cx.theme().sidebar_accent_foreground)
                            .text_color(cx.theme().sidebar_accent_foreground)
                    })
                    .on_click(cx.listener(move |s, _, w, cx| s.navigate(route, w, cx))),
            );
        }
        rail
    }

    fn local_address(&self, tint: Hsla, compact: bool, cx: &Cx) -> impl IntoElement + use<> {
        use gpui_kit::component::popover::Popover;
        let configured = (
            self.settings.http_port.unwrap_or(8080),
            self.settings.https_port.unwrap_or(8443),
        );
        let live = self.running.and_then(|r| r.ports);
        let changed_ports = live.is_some_and(|ports| ports != configured);
        let pending = changed_ports || (live.is_some() && self.restart_required);
        let label = self.t("Local proxy", "本机代理");
        let status = match self.status.as_str() {
            "Starting" => self.t("Starting…", "正在启动…"),
            "Stopping" => self.t("Stopping…", "正在停止…"),
            failure if failure.starts_with("Failed") => self.t("Failed", "启动失败"),
            _ if live.is_some() => self.t("Running", "运行中"),
            "Running"
                if self
                    .running
                    .is_some_and(|r| r.mode == qianlier::settings::NetworkMode::Capture) =>
            {
                self.t("Capture running", "抓包运行中")
            }
            "Running" => self.t("Checking listener…", "正在检查监听…"),
            _ => self.t("Stopped", "已停止"),
        };
        let port = live
            .map(|v| v.0)
            .or_else(|| (self.status != "Running").then_some(configured.0));
        let address = port.map_or_else(String::new, |v| format!("127.0.0.1:{v}"));
        let next = self.t("Pending", "待生效");
        let mut hint = format!("{label} · {address} · {status}");
        if pending {
            hint.push_str(&format!(" · {next}"));
        }
        if self.status.starts_with("Failed")
            && self.proxy_error.is_none()
            && self.proxy_pending.is_none()
        {
            hint.push_str(&format!(" · {}", self.status));
        }
        let trigger = Button::new("listener-state")
            .ghost()
            .small()
            .h_6()
            .min_w_0()
            .px_1()
            .accessibility_label(hint.clone())
            .tooltip(hint)
            .child(
                h_flex()
                    .min_w_0()
                    .text_xs()
                    .gap_2()
                    .when(!compact, |v| v.child(label))
                    .child(
                        div()
                            .size(unit(7.))
                            .rounded_full()
                            .border_1()
                            .border_color(tint)
                            .when(live.is_some(), |d| d.bg(tint)),
                    )
                    .child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(address),
                    )
                    .child(div().truncate().text_color(tint).child(status))
                    .when(pending && !compact, |v| {
                        v.child(div().text_color(cx.theme().warning).child(next))
                    }),
            );
        let ports = |label: &'static str, (http, https): (u16, u16)| {
            h_flex().justify_between().child(label).child(
                div()
                    .font_family(cx.theme().mono_font_family.clone())
                    .child(format!("HTTP {http} / HTTPS {https}")),
            )
        };
        Popover::new("proxy-address").anchor(Anchor::BottomLeft).trigger(trigger)
            .child(v_flex().w_80().text_xs().gap_2()
                .when_some(live,|v,pair|v.child(ports(self.t("At launch","启动时"),pair)))
                .when(changed_ports || live.is_none(), |v| v.child(ports(self.t("Next start","下次启动"),configured)))
                .when(pending && !changed_ports, |v| v.child(self.t("Settings take effect on restart.", "其他配置将在重启后生效。")))
                .child(div().text_color(cx.theme().muted_foreground).child(self.t(
                    "127.0.0.1 is the local client address. The default bind address is 0.0.0.0. HTTPS uses CONNECT on the HTTP port.",
                    "127.0.0.1 供本机客户端接入，默认绑定地址为 0.0.0.0。HTTPS 通过 HTTP 端口使用 CONNECT。"))))
    }

    pub(super) fn footer(&self, w: &Window, cx: &Cx) -> impl IntoElement + use<> {
        use qianlier::settings::NetworkMode;
        // Idle traffic views start their own mode even if the saved default is different.
        let mode = self.running.map(|r| r.mode).unwrap_or(match self.route {
            Route::Proxy => NetworkMode::Proxy,
            Route::Capture => NetworkMode::Capture,
            _ => self.settings.network_mode,
        });
        let mode_name = match mode {
            NetworkMode::Proxy => self.t("Proxy", "代理"),
            NetworkMode::Capture => self.t("Capture", "抓包"),
            _ => mode.label(),
        };
        let issue = self.proxy_issue();
        let compact = issue.is_some() && w.viewport_size().width < w.rem_size() * 45.;
        let status = self.service_label();
        let drops = format!("{} {}", self.t("Dropped", "丢弃记录"), self.dropped);
        let tint = if self.status.starts_with("Failed") {
            cx.theme().danger
        } else if self.transitioning() {
            cx.theme().warning
        } else if self.running.is_some() {
            cx.theme().success
        } else {
            cx.theme().muted_foreground
        };
        let timeout = self
            .pending
            .last_timeout
            .map(|_| self.t("Breakpoint timed out", "断点等待超时"));
        let mut label = format!("{status} · {drops}");
        if let Some(message) = timeout {
            label.push_str(" · ");
            label.push_str(message);
        }
        if let Some(issue) = &issue {
            label.push_str(" · ");
            label.push_str(&issue.summary);
        }
        let footer = h_flex()
            .id("service-status")
            .role(Role::Status)
            .aria_label(label)
            .border_t_1()
            .border_color(cx.theme().border)
            .px_3()
            .h(unit(if self.replaying() {
                31.
            } else if short_window(w) {
                28.
            } else {
                30.
            }))
            .flex_shrink_0()
            .gap_2()
            .text_size(unit(12.))
            .text_color(cx.theme().muted_foreground)
            .when(self.route == Route::Proxy, |v| {
                v.child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(self.local_address(tint, compact, cx)),
                )
            })
            .when(self.route != Route::Proxy, |bar| {
                bar.when(self.running.is_none_or(|r| r.ports.is_some()), |v| {
                    v.child(div().flex_shrink_0().child(mode_name))
                })
                .child(
                    div()
                        .size(unit(7.))
                        .flex_shrink_0()
                        .rounded_full()
                        .border_1()
                        .border_color(tint)
                        .when(
                            self.running.is_some()
                                || self.transitioning()
                                || self.status.starts_with("Failed"),
                            |v| v.bg(tint),
                        ),
                )
                .child(
                    div()
                        .id("listener-state")
                        .min_w_0()
                        .truncate()
                        .text_color(tint)
                        .child(status.clone())
                        .tooltip(move |w, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(status.clone()).build(w, cx)
                        }),
                )
            })
            .when(self.route != Route::Proxy, |v| v.child(div().flex_1()))
            .when_some(issue, |bar, issue| bar.child(self.error_popover(issue, cx)))
            .when_some(timeout, |bar, message| {
                if compact {
                    return bar.child(
                        div()
                            .id("timeout-warning")
                            .text_color(cx.theme().warning)
                            .child(icon(Glyph::Clock).size_4())
                            .tooltip(move |w, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(message).build(w, cx)
                            }),
                    );
                }
                bar.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(cx.theme().warning)
                        .child(message),
                )
            })
            .when_some(self.selected_packet_number(w), |bar, n| {
                bar.child(format!("{} #{n}", self.t("Selected", "已选")))
            })
            .when(
                self.dropped > 0 && (self.route != Route::Capture || self.packet_detail_only(w)),
                |bar| {
                    bar.child(
                        div()
                            .id("dropped-count")
                            .flex_shrink_0()
                            .text_color(cx.theme().warning)
                            .when(compact, |v| v.max_w(unit(56.)).truncate())
                            .child(if compact {
                                format!("{} {}", self.t("Lost", "丢弃"), self.dropped)
                            } else {
                                drops.clone()
                            })
                            .tooltip(move |w, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(drops.clone())
                                    .build(w, cx)
                            }),
                    )
                },
            )
            .when(self.route == Route::Proxy, |v| {
                v.child(self.service_picker(w, cx))
            });
        #[cfg(test)]
        let footer = gpui_kit::test::TestSupportExt::test_support(footer);
        footer
    }
}

fn short_window(w: &Window) -> bool {
    w.viewport_size().height <= w.rem_size() * 24.
}

fn nav_glyph(route: Route) -> Glyph {
    match route {
        Route::Vpn => Glyph::Shield,
        Route::Proxy => Glyph::Network,
        Route::Capture => Glyph::Activity,
        Route::Breakpoints => Glyph::CirclePause,
        Route::Rewrite => Glyph::ArrowLeftRight,
        Route::Scripts => Glyph::CodeXml,
        Route::Devices => Glyph::Smartphone,
        Route::Settings => Glyph::Settings,
    }
}
