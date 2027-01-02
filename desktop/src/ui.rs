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

// Kit Input::h only changes multiline editors. Constrain the single-line
// frame through Styled, leaving text selection, focus and IME to Kit.
pub(crate) fn field(state: &Entity<InputState>, height: f32, cx: &App) -> Input {
    let colors = palette(cx);
    Input::new(state)
        .min_h(unit(height))
        .max_h(unit(height))
        .text_size(unit(13.))
        .bg(colors.field)
        .border_color(colors.soft)
        .shadow(vec![BoxShadow {
            color: cx.theme().input,
            inset: false,
            offset: point(Pixels::ZERO, px(1.)),
            blur_radius: Pixels::ZERO,
            spread_radius: Pixels::ZERO,
        }])
}

// Selection is persistent. Kit still owns hover, focus rings and activation.
pub(crate) fn segment(button: Button, selected: bool, cx: &App) -> Button {
    button
        .selected(selected)
        .toggled(selected)
        .when(selected, |b| {
            b.bg(cx.theme().secondary)
                .text_color(cx.theme().foreground)
                .rounded(cx.theme().radius)
        })
}

pub(crate) fn toolbar(cx: &App) -> Div {
    h_flex()
        .h_12()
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
        Bell,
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
        ChartColumn,
        Gauge,
        CircleCheck,
        CircleArrowRight,
        TriangleAlert,
        CircleX,
        ShieldCheck,
        ShieldOff,
        ShieldAlert,
        Unplug,
        PlugZap,
        Braces,
        Eye,
        EyeOff,
    ]
);

// Semantic state mapping for the shared status table only. This is not an
// application-wide icon enum: other UI keeps using Glyph directly.
pub(crate) fn state_glyph(glyph: qianlier::model::status::StateGlyph) -> Option<Glyph> {
    use qianlier::model::status::StateGlyph as S;
    Some(match glyph {
        S::None => return None,
        S::Clock => Glyph::Clock,
        S::LockOpen => Glyph::LockOpen,
        S::ShieldOff => Glyph::ShieldOff,
        S::ShieldAlert => Glyph::ShieldAlert,
        S::Unplug => Glyph::Unplug,
        S::CircleCheck => Glyph::CircleCheck,
        S::CircleArrowRight => Glyph::CircleArrowRight,
        S::TriangleAlert => Glyph::TriangleAlert,
        S::CircleX => Glyph::CircleX,
        S::CircleAlert => Glyph::CircleAlert,
        S::ArrowLeftRight => Glyph::ArrowLeftRight,
        S::Eye => Glyph::Eye,
        S::EyeOff => Glyph::EyeOff,
    })
}

pub(crate) fn state_color(tone: qianlier::model::status::StatusTone, cx: &App) -> Hsla {
    use qianlier::model::status::StatusTone as T;
    match tone {
        T::Neutral => cx.theme().muted_foreground,
        T::Success => cx.theme().success,
        T::Info => cx.theme().info,
        T::Warning => cx.theme().warning,
        T::Danger => cx.theme().danger,
    }
}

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
    pub capture_run: FocusHandle,
    pub notifications: FocusHandle,
    pub notification_heading: FocusHandle,
    pub active_route: FocusHandle,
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
            capture_run: trigger(),
            notifications: trigger(),
            notification_heading: cx.focus_handle().tab_stop(false),
            active_route: trigger(),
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
            // Opening a menu takes the same overlay space as the alert.
            // Fold the card while retaining bell history and recovery state.
            if let Some(root) = w.root::<gpui_kit::base::Root>().flatten()
                && let Ok(view) = root.read(cx).view().clone().downcast::<Workspace>()
            {
                view.update(cx, |s, cx| s.fold_notifications(w, cx));
            }
            build(menu.action_context(target.clone()), w, cx)
        })
}

// Application roles that Kit does not expose. Resolve at paint time so
// changing appearance never invalidates a reader, selection or draft.
pub(crate) struct Palette {
    pub(crate) code_key: Hsla,
    pub(crate) code_string: Hsla,
    pub(crate) code_number: Hsla,
    pub(crate) code_literal: Hsla,
    pub(crate) line_hover: Hsla,
    pub(crate) search_hit: Hsla,
    pub(crate) warning_surface: Hsla,
    pub(crate) danger_surface: Hsla,
    pub(crate) soft: Hsla,
    pub(crate) field: Hsla,
    pub(crate) diff_surface: Hsla,
}
pub(crate) fn palette(cx: &App) -> Palette {
    let color = |day, night| rgb(if cx.theme().is_dark() { night } else { day }).into();
    Palette {
        code_key: color(0x6841af, 0xc5a6ff),
        code_string: color(0x006b60, 0x79d8c3),
        code_number: color(0x99500f, 0xffc28b),
        code_literal: color(0x214fb8, 0x93baff),
        line_hover: color(0xf7f8fd, 0x242630),
        search_hit: color(0xffe7ad, 0x745024),
        warning_surface: color(0xfff3df, 0x382a1d),
        danger_surface: color(0xffedf0, 0x41252f),
        soft: color(0xd7d9e2, 0x424550),
        field: color(0xffffff, 0x22242b),
        diff_surface: color(0xe9edff, 0x2c3256),
    }
}

pub(super) fn install(cx: &mut App) {
    Theme::update(cx, |theme| {
        for config in [&mut theme.light_theme, &mut theme.dark_theme] {
            let config = Rc::make_mut(config);
            config.radius = Some(6);
            config.radius_lg = Some(11);
            config.shadow = Some(false);
            let dark = config.mode.is_dark();
            let c = &mut config.colors;
            let color = |light: &'static str, night: &'static str| {
                Some(SharedString::from(if dark { night } else { light }))
            };
            c.sidebar = color("#f3f4f7", "#14151a");
            c.background = color("#ffffff", "#1b1c21");
            c.muted = color("#eff0f5", "#282a32");
            c.foreground = color("#20222b", "#edeef5");
            c.muted_foreground = color("#5b606e", "#b0b3c2");
            c.border = color("#dcdee6", "#34363f");
            c.primary = color("#4757d6", "#a6afff");
            c.primary_foreground = color("#ffffff", "#17193d");
            c.primary_hover = color("#3949c7", "#b8c0ff");
            c.primary_active = color("#303fae", "#949ffc");
            c.switch = color("#7c8090", "#808596");
            c.switch_thumb = c.background.clone();
            c.success = color("#006a4b", "#6bdab2");
            c.warning = color("#904e00", "#f7c073");
            c.danger = color("#b22439", "#ff909b");
            // Timing tracks: upstream and wait / overlap.
            c.chart_1 = color("#1e40af", "#71c9d9");
            c.chart_5 = color("#7537aa", "#cca8ff");
            c.info = color("#3344b6", "#bcc4ff");
            c.list = color("#fbfbfd", "#191a20");
            c.list_hover = c.muted.clone();
            c.secondary = color("#e4e6ef", "#353845");
            // Kit clamps list/table selection to 20% opacity, so seed a darker
            // neutral that blends to a visible gray on both list surfaces.
            c.list_active = color("#5a5c64", "#b0b2ba");
            c.list_active_border = c.border.clone();
            c.table_row_border = color("#ebecf1", "#2b2d36");
            c.title_bar = color("#f9f9fb", "#191a1f");
            c.status_bar = c.title_bar.clone();
            c.accent = color("#eceef2", "#2c2e38");
            c.accent_foreground = c.foreground.clone();
            c.secondary_hover = c.muted.clone();
            c.secondary_active = color("#d5d8e2", "#414451");
            c.secondary_foreground = c.foreground.clone();
            c.sidebar_foreground = color("#505667", "#c2c5d2");
            c.sidebar_accent = c.secondary.clone();
            c.sidebar_accent_foreground = c.foreground.clone();
            c.sidebar_border = c.border.clone();
            c.popover = color("#ffffff", "#25262e");
            c.popover_foreground = c.foreground.clone();
            c.tab_bar = c.title_bar.clone();
            c.tab_foreground = c.muted_foreground.clone();
            c.tab_active = c.secondary.clone();
            c.tab_active_foreground = c.foreground.clone();
            c.ring = color("#4456dc", "#9faaff");
            c.drag_border = c.primary.clone();
            c.input = c.switch.clone();
            c.button = color("#ffffff", "#22242b");
            c.button_foreground = c.foreground.clone();
            c.button_hover = c.muted.clone();
            c.button_active = c.secondary.clone();
            c.button_primary = c.primary.clone();
            c.button_primary_hover = c.primary_hover.clone();
            c.button_primary_active = c.primary_active.clone();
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

// Keep one live hint for pointer and keyboard. An independent hover overlay
// would retain its old action while diagnostics or keyboard focus change.
#[derive(Default)]
struct ActionHint {
    visible: bool,
    timer: Option<Task<()>>,
}

impl ActionHint {
    fn hover(&mut self, inside: &bool, _: &mut Window, cx: &mut Context<Self>) {
        self.visible = false;
        self.timer = inside.then(|| {
            cx.spawn(async move |hint, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(420))
                    .await;
                if let Err(error) = hint.update(cx, |hint, cx| {
                    hint.visible = true;
                    cx.notify();
                }) {
                    eprintln!("Action hint closed: {error}");
                }
            })
        });
        cx.notify();
    }
}

// Keep a disabled action in the keyboard help order without making it
// clickable. The help is outside the button and never affects its width.
pub(crate) fn hinted_action(
    id: &'static str,
    button: Button,
    focus: &FocusHandle,
    disabled: bool,
    hint: String,
    w: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    use gpui_kit::base::ElementExt as _;
    let hover = w.use_keyed_state(id, cx, |_, _| ActionHint::default());
    let keyboard = w.last_input_was_keyboard() && focus.is_focused(w);
    let help = keyboard || (!w.last_input_was_keyboard() && hover.read(cx).visible);
    h_flex()
        .id(SharedString::from(format!("{id}-target")))
        .on_hover(w.listener_for(&hover, ActionHint::hover))
        .relative()
        .flex_shrink_0()
        .when(disabled, |v| v.track_focus(focus))
        .when(disabled && keyboard, |v| {
            v.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(cx.theme().radius)
                    .border_2()
                    .border_color(cx.theme().ring),
            )
        })
        .child(
            button
                .when(!disabled, |b| b.track_focus(focus))
                .size_8()
                .p_0()
                .disabled(disabled),
        )
        .when(help, |v| {
            let text = div()
                .id(id)
                .max_w_full()
                .rounded(cx.theme().radius)
                .shadow_md()
                .p_2()
                .text_xs()
                .bg(cx.theme().popover)
                .text_color(cx.theme().popover_foreground)
                .child(hint);
            #[cfg(test)]
            let text = gpui_kit::test::TestSupportExt::test_support(text);
            // Measure before the deferred overlay paints, so multiline hints
            // and the notification stack cannot occupy the same space.
            v.child(
                h_flex()
                    .absolute()
                    .top_9()
                    .right_0()
                    .w_56()
                    .justify_end()
                    .child(deferred(text))
                    .on_prepaint(Workspace::protect_toolbar),
            )
        })
}

// Same view box and optical center for both actions.
const PLAY: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6.5 3.5Q6.5 2 8 2.8L22 11Q23.5 12 22 13L8 21.2Q6.5 22 6.5 20.5Z"/></svg>"#;
const STOP: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="3" y="3" width="18" height="18" rx="2.5"/></svg>"#;

impl Workspace {
    pub(crate) fn run_button(&self, w: &mut Window, cx: &mut Cx) -> impl IntoElement + use<> {
        use gpui_kit::base::motion::{Transition, transition};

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
            _ if self.route == Route::Proxy && !self.in_network_tool() => {
                if stop {
                    self.t("Stop", "停止")
                } else {
                    self.t("Start", "开始")
                }
            }
            _ => {
                if stop {
                    self.t("Stop proxy", "停止代理")
                } else {
                    self.t("Start proxy", "启动代理")
                }
            }
        };
        let disabled = !self.can_toggle_proxy();
        let motion = Transition::new(Duration::from_millis(100));
        let progress = transition("run-action", f32::from(stop), motion.clone(), w, cx);
        let opacity = transition(
            "run-enabled",
            if disabled { 0.62 } else { 1.0 },
            motion,
            w,
            cx,
        );
        let tint = cx.theme().foreground;
        let shortcut = if stop { "⌘." } else { "⌘↩" };
        let hint = if self.stop_blocked() {
            self.t(
                "Restore system proxy settings before stopping",
                "停止前请先恢复系统代理设置",
            )
            .to_owned()
        } else if self.system_writing() && !busy {
            self.t("Waiting for system proxy changes…", "正在等待系统代理变更…")
                .to_owned()
        } else if busy {
            label.to_owned()
        } else {
            format!("{label} · {shortcut}")
        };
        let mark = |data, alpha| {
            Icon::default()
                .data(data)
                .size_4()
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
        let button = Button::new("run")
            .custom(
                ButtonCustomVariant::new(cx)
                    .foreground(tint)
                    .hover(cx.theme().muted)
                    .active(cx.theme().border),
            )
            .text_color(tint)
            .opacity(opacity)
            .child(slot)
            .accessibility_label(label)
            .on_click(cx.listener(|s, _, w, cx| s.toggle_proxy(w, cx)));
        hinted_action(
            "run-hint",
            button,
            &self.menu_focus.run,
            disabled,
            hint,
            w,
            cx,
        )
    }

    pub(crate) fn capture_run_button(
        &self,
        w: &mut Window,
        cx: &mut Cx,
    ) -> impl IntoElement + use<> {
        use gpui_kit::base::motion::{Transition, transition};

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
            (true, false) => self.t("Stop capture", "停止抓包"),
            (false, false) => self.t("Start capture", "开始抓包"),
        };
        let disabled = !self.can_toggle(cx);
        let motion = Transition::new(Duration::from_millis(100));
        let progress = transition("capture-run-action", f32::from(stop), motion.clone(), w, cx);
        let opacity = transition(
            "capture-run-enabled",
            if disabled { 0.62 } else { 1.0 },
            motion,
            w,
            cx,
        );
        let tint = cx.theme().foreground;
        let hint = if self.stop_blocked() {
            self.t(
                "Restore system proxy settings before stopping",
                "停止前请先恢复系统代理设置",
            )
            .to_owned()
        } else if self.system_writing() && !busy {
            self.t("Waiting for system proxy changes…", "正在等待系统代理变更…")
                .to_owned()
        } else if self.route == Route::Capture
            && !stop
            && !busy
            && self.pages.capture.missing_interface(cx)
        {
            self.t("Choose an interface first", "请先选择抓包接口")
                .to_owned()
        } else {
            label.to_owned()
        };
        let mark = |data, alpha| {
            Icon::default()
                .data(data)
                .size_4()
                .absolute()
                .opacity(alpha)
        };
        let slot = h_flex()
            .id("capture-run-slot")
            .relative()
            .size_6()
            .flex_shrink_0()
            .justify_center()
            .child(mark(PLAY, 1.0 - progress))
            .child(mark(STOP, progress));
        #[cfg(test)]
        let slot = gpui_kit::test::TestSupportExt::test_support(slot);
        let button = Button::new("capture-run")
            .custom(
                ButtonCustomVariant::new(cx)
                    .foreground(tint)
                    .hover(cx.theme().muted)
                    .active(cx.theme().border),
            )
            .text_color(tint)
            .opacity(opacity)
            .child(slot)
            .accessibility_label(label)
            .on_click(cx.listener(|s, _, w, cx| s.toggle_capture(w, cx)));
        hinted_action(
            "capture-run-hint",
            button,
            &self.menu_focus.capture_run,
            disabled,
            hint,
            w,
            cx,
        )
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
        // A pointer click on appearance should not steal the editor caret.
        // Keyboard activation leaves focus on the command itself.
        let prior = w.use_keyed_state("theme-return", cx, |_, _| None::<FocusHandle>);
        let focus = prior.clone();
        let lang = self.t("切换到中文", "Switch to English");
        let brand = h_flex()
            .id("title-brand")
            .gap_1()
            .text_size(unit(13.))
            .flex_1()
            .min_w_0()
            .overflow_hidden()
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
            });
        #[cfg(test)]
        let brand = gpui_kit::test::TestSupportExt::test_support(brand);
        let controls = h_flex()
            .id("title-controls")
            .gap_1()
            .when(compact, |v| v.gap_0p5())
            .flex_shrink_0()
            .when(!self.replaying(), |v| {
                v.child(self.system_button(w, cx))
                    .child(self.run_button(w, cx))
                    .child(div().w_px().mx_1().h_5().bg(cx.theme().border))
            })
            .when(!self.replaying(), |v| {
                v.child(
                    icon_button("github", Glyph::Github, "GitHub · fancy2110/qianlier")
                        .cursor_pointer()
                        .on_click(|_, _, cx| cx.open_url("https://github.com/fancy2110/qianlier")),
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
                div()
                    .capture_any_mouse_down(move |_, w, cx| {
                        let current = w.focused(cx);
                        prior.update(cx, |old, _| *old = current);
                    })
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
                        .on_click(cx.listener(
                            move |s, event: &ClickEvent, w, cx| {
                                Theme::change(
                                    if cx.theme().is_dark() {
                                        ThemeMode::Light
                                    } else {
                                        ThemeMode::Dark
                                    },
                                    Some(w),
                                    cx,
                                );
                                if matches!(event, ClickEvent::Mouse(_))
                                    && let Some(handle) = focus.update(cx, |old, _| old.take())
                                {
                                    w.focus(&handle, cx);
                                }
                                s.save_appearance(w, cx);
                            },
                        )),
                    ),
            )
            .child(self.bell(w, cx));
        #[cfg(test)]
        let controls = gpui_kit::test::TestSupportExt::test_support(controls);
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
            .bg(cx.theme().title_bar)
            .border_color(cx.theme().border)
            .child(brand)
            .child(controls)
    }

    pub(super) fn rail(&self, w: &Window, cx: &Cx) -> Div {
        use crate::inspector::NetworkTool;
        let short = short_window(w);
        let narrow = w.viewport_size().width < w.rem_size() * 45.;
        let scale = f32::from(w.rem_size()) / 16.;
        let compact = short || narrow;
        let title_h = if compact { 38. } else { 44. };
        let footer_h = 30.;
        let viewport_h = f32::from(w.viewport_size().height);
        let pad_y = if short { 4. } else { 8. };
        let gap = if short { 1. } else { 2. };
        let section_h = 15.;
        let slots = 10.;
        let gaps = slots + 1.;
        let base_h = if compact { 32. } else { 38. };
        // Ten icon buttons, the tools heading and the footer/title bars must
        // share short windows without pushing Settings out of reach.
        let available = viewport_h - (title_h + footer_h) * scale;
        let button_h = ((available - (pad_y * 2. + gap * gaps + section_h) * scale - 2. * scale)
            / slots)
            .clamp(18. * scale, base_h * scale);
        let button_w = (if narrow { 32. } else { 38. }) as f32 * scale;
        let glyph_size = (button_h * 0.62).min(19. * scale);
        let radius = w.rem_size() * 0.625;
        let idle_fg = cx.theme().sidebar_foreground;
        let active_bg = cx.theme().secondary;
        let active_fg = cx.theme().foreground;
        let rail_button = |id: &'static str,
                           glyph: Glyph,
                           label: &'static str,
                           active: bool,
                           track_route: bool| {
            Button::new(id)
                .ghost()
                .small()
                .child(icon(glyph).size(px(glyph_size)))
                .accessibility_label(label)
                .tooltip(label)
                .selected(active)
                .toggled(active)
                .w(px(button_w))
                .h(px(button_h))
                .rounded(radius)
                .text_color(idle_fg)
                .when(active, |b| {
                    let b = b.bg(active_bg).text_color(active_fg);
                    if track_route {
                        b.track_focus(&self.menu_focus.active_route)
                    } else {
                        b
                    }
                })
        };
        let mut rail = v_flex()
            .w(unit(if narrow { 44. } else { 54. }))
            .flex_shrink_0()
            .items_center()
            .py(unit(pad_y))
            .gap(unit(gap))
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border);
        for (route, id, zh) in ROUTES {
            if route == Route::Settings {
                rail = rail.child(
                    v_flex()
                        .items_center()
                        .gap(unit(2.))
                        .child(div().w(unit(20.)).h_px().bg(cx.theme().border))
                        .child(
                            div()
                                .text_size(unit(10.))
                                .line_height(unit(12.))
                                .text_color(cx.theme().muted_foreground)
                                .child(self.t("Tools", "工具")),
                        ),
                );
                for tool in NetworkTool::ALL {
                    let (en, zh) = tool.label();
                    let label = self.t(en, zh);
                    rail = rail.child(
                        rail_button(
                            tool.id(),
                            tool_glyph(tool),
                            label,
                            self.network_tool_active(tool),
                            false,
                        )
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.toggle_network_tool(tool, w, cx)),
                        ),
                    );
                }
                rail = rail.child(div().flex_1());
            }
            let label = self.t(id, zh);
            let active = if route == Route::Proxy {
                self.route == Route::Proxy && !self.in_network_tool()
            } else {
                route == self.route || (route == Route::Devices && self.route == Route::Vpn)
            };
            rail = rail.child(
                rail_button(id, nav_glyph(route), label, active, true).on_click(cx.listener(
                    move |s, _, w, cx| {
                        let route_changed = s.route != route;
                        let proxy_tool_was_open =
                            route == Route::Proxy && s.route == Route::Proxy && s.in_network_tool();
                        if route == Route::Proxy {
                            s.open_proxy(w, cx);
                        } else {
                            s.navigate(route, w, cx);
                        }
                        let transitioned = route_changed || proxy_tool_was_open;
                        let target_has_focus = w.focused(cx).is_some_and(|focused| {
                            focused == s.menu_focus.active_route
                                || (s.route == Route::Proxy
                                    && (focused == s.list_focus
                                        || focused == s.query.read(cx).focus_handle(cx)))
                        });
                        if transitioned && !target_has_focus {
                            w.focus(&s.menu_focus.active_route, cx);
                        }
                    },
                )),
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
        let compact = w.viewport_size().width < w.rem_size() * 45.;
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
        let show_restart = self.restart_required
            && (matches!(self.route, Route::Breakpoints | Route::Rewrite)
                || (self.route == Route::Scripts && self.running.is_none()));
        let narrow_address = compact && (self.dropped > 0 || timeout.is_some());
        let footer = h_flex()
            .id("service-status")
            .role(Role::Status)
            .aria_label(label)
            .border_t_1()
            .border_color(cx.theme().border)
            .px_3()
            .h(unit(30.))
            .bg(cx.theme().status_bar)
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
                        .child(self.local_address(tint, narrow_address, cx)),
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
            .when(show_restart, |bar| {
                let hint = self.t(
                    "Restart the proxy to apply saved changes.",
                    "请重启代理以应用已保存的更改。",
                );
                let notice = div()
                    .id("rules-restart")
                    .role(Role::Status)
                    .aria_label(hint)
                    .flex_shrink_0()
                    .text_color(cx.theme().warning)
                    .child(self.t("Restart required", "需重启代理"))
                    .tooltip(move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(hint).build(w, cx)
                    });
                #[cfg(test)]
                let notice = gpui_kit::test::TestSupportExt::test_support(notice);
                bar.child(notice)
            })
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

fn tool_glyph(tool: crate::inspector::NetworkTool) -> Glyph {
    use crate::inspector::NetworkTool;
    match tool {
        NetworkTool::Stats => Glyph::ChartColumn,
        NetworkTool::Dns => Glyph::Globe,
        NetworkTool::Load => Glyph::Gauge,
    }
}

#[cfg(test)]
mod tests {
    use super::{Glyph, WorkbenchIcons, state_glyph};
    use gpui_kit::AssetSource as _;
    use qianlier::model::status::StateGlyph as S;

    #[test]
    fn every_state_glyph_is_embedded_for_offline_first_frame() {
        for state in [
            S::None,
            S::Clock,
            S::LockOpen,
            S::ShieldOff,
            S::ShieldAlert,
            S::Unplug,
            S::CircleCheck,
            S::CircleArrowRight,
            S::TriangleAlert,
            S::CircleX,
            S::CircleAlert,
            S::ArrowLeftRight,
            S::Eye,
            S::EyeOff,
        ] {
            let Some(glyph) = state_glyph(state) else {
                assert_eq!(state, S::None);
                continue;
            };
            assert!(
                Glyph::ALL.contains(&glyph),
                "{state:?} is not a bundled name"
            );
            let loaded = WorkbenchIcons
                .load(&glyph.path())
                .unwrap_or_else(|error| panic!("{state:?}: {error}"));
            assert!(
                loaded.is_some_and(|bytes| !bytes.is_empty()),
                "{state:?} is missing from WorkbenchIcons"
            );
            let release = gpui_kit::assets::AllAssets
                .load(&glyph.path())
                .unwrap_or_else(|error| panic!("{state:?}: {error}"));
            assert!(
                release.is_some_and(|bytes| !bytes.is_empty()),
                "{state:?} is missing from AllAssets"
            );
        }
    }

    #[test]
    fn unlock_has_no_asset_and_uses_existing_substitutes() {
        assert!(
            !Glyph::ALL
                .iter()
                .any(|glyph| glyph.path().contains("unlock"))
        );
        assert!(Glyph::ALL.contains(&Glyph::LockOpen));
        assert!(Glyph::ALL.contains(&Glyph::ShieldOff));
    }
}
