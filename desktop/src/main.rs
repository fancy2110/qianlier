use gpui_kit::{
    component::{
        ActiveTheme, Selectable, Sizable, Theme, ThemeMode,
        button::*,
        h_flex,
        input::{Input, InputState},
        v_flex,
    },
    *,
};

const ROUTES: [(&str, &str); 7] = [
    ("Proxy", "代理"),
    ("Capture", "抓包"),
    ("Breakpoints", "断点"),
    ("Rewrite", "重写"),
    ("Scripts", "脚本"),
    ("Devices", "设备"),
    ("Settings", "设置"),
];

struct Workspace {
    route: usize,
    chinese: bool,
    query: Entity<InputState>,
}
impl Workspace {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("URL / Host"));
        Self {
            route: 0,
            chinese: true,
            query,
        }
    }
    fn t(&self, en: &'static str, zh: &'static str) -> &'static str {
        if self.chinese { zh } else { en }
    }
}
impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut nav = v_flex()
            .bg(cx.theme().sidebar)
            .w_32()
            .flex_shrink_0()
            .p_2()
            .gap_1();
        for (ix, &(en, zh)) in ROUTES.iter().enumerate() {
            nav = nav.child(
                Button::new(en)
                    .ghost()
                    .small()
                    .selected(self.route == ix)
                    .label(self.t(en, zh))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.route = ix;
                        cx.notify()
                    })),
            );
        }
        let bar = h_flex()
            .gap_2()
            .p_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child("Qianlier")
            .child(div().flex_1())
            .child(
                Button::new("locale")
                    .small()
                    .ghost()
                    .label(self.t("中文", "English"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.chinese = !this.chinese;
                        cx.notify()
                    })),
            )
            .child(
                Button::new("theme")
                    .small()
                    .ghost()
                    .label(self.t("Theme", "主题"))
                    .on_click(|_, window, cx| {
                        Theme::change(
                            if cx.theme().is_dark() {
                                ThemeMode::Light
                            } else {
                                ThemeMode::Dark
                            },
                            Some(window),
                            cx,
                        )
                    }),
            );
        v_flex()
            .size_full()
            .text_sm()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(bar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(nav)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .p_2()
                            .child(Input::new(&self.query)),
                    ),
            )
            .child(
                h_flex()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .px_3()
                    .h_7()
                    .child(self.t("Idle", "空闲")),
            )
    }
}
fn main() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1220.), px(790.)),
                cx,
            ))),
            window_min_size: Some(size(px(880.), px(540.))),
            ..Default::default()
        };
        if let Err(error) = gpui_kit::open_window(options, cx, |window, cx| {
            window.set_window_title("Qianlier — Traffic Inspector");
            cx.activate(true);
            cx.new(|cx| Workspace::new(window, cx))
        }) {
            eprintln!("Window failed: {error}");
            cx.quit();
        }
    });
}
