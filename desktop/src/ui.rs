//! Workbench geometry follows the 16-unit rem grid in the original shell.
//! Kit owns focus, keyboard activation, disabled states and overlay dismissal.
use super::*;
pub(crate) use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{Icon, TitleBar};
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
        Ellipsis,
        Moon,
        Sun,
        Play,
        Square,
        RefreshCw,
        Shield,
        Search,
        Copy,
        Trash,
        Upload,
        Download,
        Activity,
        ArrowLeftRight,
        CirclePause,
        CodeXml,
        Network,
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
        .small()
        .size_6()
        .icon(icon(glyph))
        .accessibility_label(label.clone())
        .tooltip(label)
}

// Install both palettes together so appearance changes share the same roles.
pub(super) fn install(cx: &mut App) {
    Theme::update(cx, |theme| {
        for config in [&mut theme.light_theme, &mut theme.dark_theme] {
            let config = Rc::make_mut(config);
            config.radius = Some(5);
            config.radius_lg = Some(9);
            config.shadow = Some(false);
            let dark = config.mode.is_dark();
            let c = &mut config.colors;
            let color = |light: &'static str, night: &'static str| {
                Some(SharedString::from(if dark { night } else { light }))
            };
            c.sidebar = color("#f4f7fb", "#10151d");
            c.background = color("#ffffff", "#151b24");
            c.muted = color("#eaf0f6", "#202935");
            c.foreground = color("#192435", "#e9eff7");
            c.muted_foreground = color("#536479", "#a6b6ca");
            c.border = color("#d9e1eb", "#303b49");
            c.primary = color("#1667bc", "#75b7ff");
            c.primary_foreground = color("#ffffff", "#0b2037");
            // Kit halves the track opacity when disabled, leaving the thumb opaque.
            c.switch = color("#68788e", "#8190a4");
            c.switch_thumb = color("#ffffff", "#ffffff");
            c.success = color("#137d41", "#56c37a");
            c.warning = color("#9d6810", "#eaaf49");
            c.danger = color("#be292d", "#f6635e");
            c.info = color("#155eaa", "#91caff");
            c.chart_5 = color("#764eaf", "#b191ea");
            // Kit clamps active row backgrounds to 20% alpha. Use the full tint.
            c.list_active = c.primary.clone();
            c.list_hover = c.muted.clone();
            c.accent = color("#dcecff", "#203d5c");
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
            c.input = c.border.clone();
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
        button("run", label)
            .icon(icon(if stop || stopping {
                Glyph::Square
            } else {
                Glyph::Play
            }))
            .h_7()
            .min_w(unit(84.))
            .text_xs()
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
        let compact = w.viewport_size().width < w.rem_size() * 44.;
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
            .h(unit(if short_window(w) { 38. } else { 44. }))
            .pr_3()
            .bg(cx.theme().sidebar)
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_1()
                    .text_size(unit(13.))
                    .min_w_0()
                    .when(
                        !compact
                            || !proxy
                            || self.chinese && !self.transitioning() && !self.system_writing(),
                        |v| {
                            v.child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Qianlier"),
                            )
                        },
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
                    .gap_0p5()
                    .flex_shrink_0()
                    .when(proxy, |v| {
                        v.gap_1()
                            .child(self.system_switch(compact, cx))
                            .child(
                                self.run_button(cx)
                                    .min_w(unit(if compact { 64. } else { 78. })),
                            )
                            .child(div().w_px().mx_1().h_5().bg(cx.theme().border))
                    })
                    .child(
                        icon_button("github", Glyph::Github, "GitHub · fancy2110/qianlier")
                            .w_7()
                            .cursor_pointer()
                            .on_click(|_, _, cx| {
                                cx.open_url("https://github.com/fancy2110/qianlier")
                            }),
                    )
                    .child(
                        button("locale", self.t("中", "EN"))
                            .w_7()
                            .px_0()
                            .text_xs()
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
                        .w_7()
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
        let mut rail = v_flex()
            .w(unit(if short { 40. } else { 44. }))
            .flex_shrink_0()
            .items_center()
            .py(if short { unit(4.) } else { unit(8.) })
            .gap_0p5()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border);
        for (route, id, zh) in ROUTES {
            let label = self.t(id, zh);
            let active = route == self.route;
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
                    .size(if short { unit(30.) } else { unit(34.) })
                    .rounded(cx.theme().radius)
                    .text_color(cx.theme().sidebar_foreground)
                    .when(active, |b| {
                        b.bg(cx.theme().sidebar_accent)
                            .text_color(cx.theme().sidebar_accent_foreground)
                    })
                    .on_click(cx.listener(move |s, _, w, cx| s.navigate(route, w, cx))),
            );
        }
        rail
    }

    pub(super) fn footer(&self, w: &Window, cx: &App) -> impl IntoElement + use<> {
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
            .h(unit(26.))
            .flex_shrink_0()
            .gap_2()
            .text_size(unit(11.))
            .text_color(cx.theme().muted_foreground)
            .child(div().size(unit(7.)).flex_shrink_0().rounded_full().bg(tint))
            .child(div().min_w_0().truncate().text_color(tint).child(status))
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
            .when(self.dropped > 0 && self.route != Route::Capture, |bar| {
                bar.child(
                    div()
                        .flex_shrink_0()
                        .text_color(cx.theme().warning)
                        .child(drops),
                )
            });
        #[cfg(test)]
        let footer = gpui_kit::test::TestSupportExt::test_support(footer);
        footer
    }
}

fn short_window(w: &Window) -> bool {
    w.viewport_size().height < w.rem_size() * 22.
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
