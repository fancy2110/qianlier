use gpui::{App, Context, SharedString};
use gpui_component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};

use crate::ui::settings_window::SettingsWindow;

pub fn proxy_setting_page(resettable: bool, cx: &mut Context<SettingsWindow>) -> SettingPage {
    let view = cx.entity();

    SettingPage::new("Proxy")
        .resettable(resettable)
        .groups(vec![SettingGroup::new().title("Proxy").items(vec![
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
                            move |cx: &App| {
                                SharedString::from("normal".to_string())
                            }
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
            ])])
}
