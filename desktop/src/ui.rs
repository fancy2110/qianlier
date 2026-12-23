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
        ListFilter,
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
    pub clear: FocusHandle,
    pub cancel: FocusHandle,
    pub dialog: FocusHandle,
    pub filter: FocusHandle,
    pub device: FocusHandle,
    pub edit_plan: FocusHandle,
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
            clear: trigger(),
            cancel: trigger(),
            dialog: cx.focus_handle(),
            filter: trigger(),
            device: trigger(),
            edit_plan: trigger(),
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

impl Workspace {
    pub(crate) fn run_button(&self, cx: &Cx) -> Button {
        let stop = self.status == "Running";
        let label = match self.status.as_str() {
            "Starting" => self.t("Starting…", "正在启动…"),
            "Stopping" => self.t("Stopping…", "正在停止…"),
            "Running" => self.t("Stop", "停止"),
            _ => self.t("Start", "开始"),
        };
        let stopping = self.status == "Stopping";
        let tint = cx.theme().danger;
        let shortcut = if stop { "⌘." } else { "⌘↩" };
        Button::new("run")
            .small()
            .h_8()
            .label(label)
            .when(!self.transitioning(), |b| {
                b.tooltip(format!("{label} · {shortcut}"))
            })
            .when(!stop && !stopping, |b| b.primary())
            .when(stop, |b| {
                b.text_color(tint)
                    .bg(tint.opacity(0.12))
                    .border_color(tint.opacity(0.35))
            })
            .disabled(!self.can_toggle(cx))
            .on_click(cx.listener(|s, _, w, cx| s.toggle(w, cx)))
    }

    pub(super) fn title(&self, w: &Window, cx: &Cx) -> TitleBar {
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
                    .when(!proxy || !compact, |v| {
                        v.child(
                            div()
                                .truncate()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("· {route}")),
                        )
                    })
                    .when(proxy, |v| v.child(self.listener_status(compact, cx))),
            )
            .child(
                h_flex()
                    .gap_1()
                    .when(compact, |v| v.gap_0p5())
                    .flex_shrink_0()
                    .when(
                        self.route == Route::Capture && self.packet_detail_only(w),
                        |v| v.child(self.run_button(cx)),
                    )
                    .when(proxy, |v| {
                        v.child(self.system_switch(compact, cx))
                            .child(self.run_button(cx))
                            .child(div().w_px().mx_1().h_5().bg(cx.theme().border))
                    })
                    .child(
                        icon_button("github", Glyph::Github, "GitHub · fancy2110/qianlier")
                            .cursor_pointer()
                            .on_click(|_, _, cx| {
                                cx.open_url("https://github.com/fancy2110/qianlier")
                            }),
                    )
                    .child(
                        button("locale", self.t("中", "EN"))
                            .size_8()
                            .px_0()
                            .accessibility_label(lang)
                            .tooltip(lang)
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.chinese = !s.chinese;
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

    pub(super) fn footer(&self, w: &Window, cx: &App) -> impl IntoElement + use<> {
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
        let footer = h_flex()
            .id("service-status")
            .role(Role::Status)
            .aria_label(label)
            .border_t_1()
            .border_color(cx.theme().border)
            .px_3()
            .h(unit(if short_window(w) { 28. } else { 30. }))
            .flex_shrink_0()
            .gap_2()
            .text_size(unit(12.))
            .text_color(cx.theme().muted_foreground)
            .when(self.running.is_none_or(|r| r.ports.is_some()), |v| {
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
            .child(div().flex_1())
            .when_some(timeout, |bar, message| {
                bar.child(
                    div()
                        .flex_shrink_0()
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
                            .flex_shrink_0()
                            .text_color(cx.theme().warning)
                            .child(drops),
                    )
                },
            );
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
