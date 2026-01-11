use gpui::{
    App, AppContext, Context, Entity, IntoElement, ParentElement, SharedString, Styled, Window,
};
use gpui_component::{
    IconName, Sizable,
    checkbox::Checkbox,
    h_flex,
    input::{Input, InputState, NumberInput},
    setting::{
        NumberFieldOptions, SettingField, SettingFieldElement, SettingGroup, SettingItem,
        SettingPage,
    },
};

use crate::ui::settings_window::SettingsWindow;

pub struct ProxySettings {
    pub dynamic_port: bool,
    pub port: Entity<InputState>,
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
                    {
                        let proxy = self.proxy_settings.clone();
                        SettingItem::render(move |options, window, cx| {
                            h_flex()
                                .gap_x_3()
                                .child("Port:")
                                // .child(Input::new(&proxy.port).small().w_1_3())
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
                        })
                    },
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
