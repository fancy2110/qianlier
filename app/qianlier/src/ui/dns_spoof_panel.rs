use gpui::{
    self, div, px, App, AppContext as _, ClickEvent, Context, Entity, FocusHandle, Focusable,
    FontWeight, IntoElement, ParentElement, Render, SharedString, Styled, Window,
};
use gpui_component::{
    button::Button, h_flex, v_flex, ActiveTheme as _, Sizable as _,
};
use proxy::dns_spoof::{DnsSpoofEngine, DnsSpoofRule};

pub(crate) struct DnsSpoofPanel {
    focus_handle: FocusHandle,
    engine: DnsSpoofEngine,
}

impl DnsSpoofPanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            engine: DnsSpoofEngine::load(),
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn remove_rule(&mut self, id: &str, cx: &mut Context<Self>) {
        self.engine.remove_rule(id);
        let _ = self.engine.save();
        cx.notify();
    }
}

impl Focusable for DnsSpoofPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle { self.focus_handle.clone() }
}

fn rule_row(rule: &DnsSpoofRule, cx: &Context<DnsSpoofPanel>) -> impl IntoElement {
    let id = rule.id.clone();
    h_flex()
        .gap_3()
        .px_2()
        .py_1()
        .items_center()
        .rounded(cx.theme().radius)
        .bg(cx.theme().secondary)
        .child(
            div()
                .text_xs()
                .font_family("monospace")
                .w(px(200.))
                .child(SharedString::from(rule.host_pattern.clone())),
        )
        .child(div().text_xs().child("→"))
        .child(
            div()
                .text_xs()
                .font_family("monospace")
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().info)
                .w(px(140.))
                .child(SharedString::from(rule.target_ip.clone())),
        )
        .child(
            Button::new("del-dns-rule")
                .small()
                .child("✕")
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.remove_rule(&id, cx);
                })),
        )
}

impl Render for DnsSpoofPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rules = self.engine.rules.clone();

        v_flex()
            .p_4()
            .size_full()
            .gap_4()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .child("DNS Spoofing Rules"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Use Settings → Proxy to add DNS spoofing rules."),
            )
            .child(
                v_flex()
                    .gap_1()
                    .children(rules.iter().map(|r| rule_row(r, cx)))
            )
    }
}
