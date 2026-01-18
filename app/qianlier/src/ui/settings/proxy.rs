use gpui::{
    AnyElement, App, AppContext, Context, Entity, IntoElement, ParentElement, SharedString, Styled,
    Subscription, Window,
};
use gpui_component::{
    Sizable, h_flex,
    input::{Input, InputEvent, InputState, NumberInputEvent, StepAction},
    setting::{RenderOptions, SettingField, SettingGroup, SettingItem, SettingPage},
};

use crate::ui::settings_window::SettingsWindow;

pub struct ProxySettings {
    pub dynamic_port: bool,
    pub port: Entity<InputState>,
}

struct State {
    input: Entity<InputState>,
    initial_value: u32,
    _subscriptions: Vec<Subscription>,
}

impl ProxySettings {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Initialize fields
        let port_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("8080")
                .validate(|s, _| {
                    s.parse::<u32>()
                        .is_ok_and(|value| value >= 1024 && value <= 65535)
                })
                .placeholder("validate to limit float number.")
        });

        Self {
            port: port_input,
            dynamic_port: false,
        }
    }
}

impl SettingsWindow {
    pub fn proxy_setting_page(&self, window: &mut Window, cx: &mut Context<Self>) -> SettingPage {
        let view = cx.entity();
        SettingPage::new("Proxy")
            .resettable(self.resettable)
            .groups(vec![
                SettingGroup::new().title("Http Proxy").items(vec![
                    { SettingItem::render(render_proxy_port_field) },
                    SettingItem::new(
                        "Proxy Type",
                        SettingField::dropdown(
                            vec![
                                ("normal".into(), "Normal".into()),
                                ("https".into(), "Http".into()),
                                ("tcp".into(), "TCP".into()),
                            ],
                            {
                                let view = view.clone();
                                move |cx: &App| SharedString::from("normal".to_string())
                            },
                            {
                                let view = view.clone();
                                move |val: SharedString, cx: &mut App| {
                                    view.update(cx, |view, cx| {
                                        // view.group_variant = GroupBoxVariant::from_str(val.as_str());
                                        cx.notify();
                                    });
                                }
                            },
                        )
                        .default_value("normal"),
                    ),
                    // SettingItem::new("Proxy Host", SettingField::),
                    // SettingItem::new("Proxy Port", SettingType::Number),
                ]),
                SettingGroup::new().title("Socks Proxy").items(vec![
                    SettingItem::new(
                        "Proxy Type",
                        SettingField::dropdown(
                            vec![
                                ("normal".into(), "Normal".into()),
                                ("https".into(), "Http".into()),
                                ("tcp".into(), "TCP".into()),
                            ],
                            {
                                let view = view.clone();
                                move |cx: &App| SharedString::from("normal".to_string())
                            },
                            {
                                let view = view.clone();
                                move |val: SharedString, cx: &mut App| {
                                    view.update(cx, |view, cx| {
                                        // view.group_variant = GroupBoxVariant::from_str(val.as_str());
                                        cx.notify();
                                    });
                                }
                            },
                        )
                        .default_value("normal"),
                    ),
                    // SettingItem::new("Proxy Host", SettingField::),
                    // SettingItem::new("Proxy Port", SettingType::Number),
                ]),
            ])
    }
}

fn render_proxy_port_field(
    options: &RenderOptions,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let value = 4444;

    let state = window
        .use_keyed_state(
            SharedString::from(format!(
                "number-state-{}-{}-{}",
                options.page_ix, options.group_ix, options.item_ix
            )),
            cx,
            |window, cx| {
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder("8080")
                        .default_value("8080")
                });
                let _subscriptions = vec![cx.subscribe_in(&input, window, {
                    move |state: &mut State, input, event: &InputEvent, window, cx| match event {
                        InputEvent::Change => {
                            input.update(cx, |input, cx| {
                                let value = input.value();
                                if value == state.initial_value.to_string() {
                                    return;
                                }

                                if let Ok(value) = value.parse::<u32>() {
                                    let clamp_value = value.clamp(1024, 65535);

                                    // set_value(clamp_value, cx);
                                    // state.initial_value = clamp_value;
                                    if clamp_value != value {
                                        input.set_value(
                                            SharedString::from(clamp_value.to_string()),
                                            window,
                                            cx,
                                        );
                                    }
                                }
                            });
                        }
                        _ => {}
                    }
                })];

                State {
                    input,
                    initial_value: value,
                    _subscriptions,
                }
            },
        )
        .read(cx);

    h_flex()
        .gap_x_3()
        .child("Port:")
        .child(Input::new(&state.input).small().w_1_3())
        // .child(
        //     Checkbox::new("prefix")
        //         .label("Prefix")
        //         .checked(self.dynamic_port)
        //         .on_click(|isChecked, _, cx| {
        //             // view.prefix = !isChecked;
        //             // cx.notify();
        //         }),
        // )
        .into_any_element()
}
