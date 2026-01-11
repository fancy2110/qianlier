use gpui::{Element, ParentElement, Styled as _};
use gpui_component::{
    ActiveTheme, Icon, IconName, Sizable,
    button::Button,
    label::Label,
    setting::{SettingField, SettingGroup, SettingItem, SettingPage},
    v_flex,
};

use crate::ui::settings_window::SettingsWindow;

///
/// About page information
///
impl SettingsWindow {
    pub fn about_setting_page(&self, resettable: bool) -> SettingPage {
        SettingPage::new("About")
            .resettable(resettable)
            .group(
                SettingGroup::new().item(SettingItem::render(|_options, _, cx| {
                    v_flex()
                        .gap_3()
                        .w_full()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(IconName::GalleryVerticalEnd).size_16())
                        .child("GPUI Component")
                        .child(
                            Label::new(
                                "Rust GUI components for building fantastic cross-platform \
                            desktop application by using GPUI.",
                            )
                            .text_sm()
                            .text_color(cx.theme().muted_foreground),
                        )
                        .into_any()
                })),
            )
            .group(SettingGroup::new().title("Links").items(vec![
            SettingItem::new(
                "Website",
                SettingField::render(|options, _window, _cx| {
                    Button::new("open-url")
                        .outline()
                        .label("Website...")
                        .with_size(options.size)
                        .on_click(|_, _window, cx| {
                            cx.open_url("https://longbridge.github.io/gpui-component/");
                        })
                }),
            )
            .description("Official website and documentation for the GPUI Component."),
        ]))
    }
}
