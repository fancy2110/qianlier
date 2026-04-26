use gpui::{App, AppContext, ReadGlobal};
use gpui_component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use settings::{AppSettings, SettingsStore};

use crate::ui::settings_window::SettingsWindow;

///
/// show all information about version
///
impl SettingsWindow {
    pub(crate) fn update_setting_page(&self, resettable: bool) -> SettingPage {
        SettingPage::new("Software Update")
            .resettable(resettable)
            .groups(vec![SettingGroup::new().title("Updates").items(vec![
                SettingItem::new(
                    "Enable Notifications",
                    SettingField::switch(
                        |cx: &App| {
                            let settings = AppSettings::global(cx);
                            settings.notifications_enabled
                        },
                        |val: bool, cx: &mut App| {
                            AppSettings::global_mut(cx).notifications_enabled = val;
                        },
                    )
                    .default_value(false),
                )
                .description("Receive notifications about updates and news."),
                SettingItem::new(
                    "Auto Update",
                    SettingField::switch(
                        |cx: &App| {
                            cx.read_global(|settings: &SettingsStore, _| {
                                settings
                                    .raw_default_settings()
                                    .auto_update
                                    .is_some_and(|value| value)
                            })
                        },
                        |_val: bool, _cx: &mut App| {
                            // AppSettings::global_mut(cx).auto_update = val;
                        },
                    )
                    .default_value(false),
                )
                .description("Automatically download and install updates."),
            ])])
    }
}
