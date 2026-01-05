use gpui::{
    App, AppContext, Axis, Context, Element as _, FocusHandle, Focusable, IntoElement,
    ParentElement, Render, SharedString, StyleRefinement, Styled as _, Window, WindowHandle, div,
};
use gpui_component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, Size, Theme, ThemeMode, TitleBar,
    button::Button,
    group_box::GroupBoxVariant,
    h_flex,
    label::Label,
    setting::{NumberFieldOptions, SettingField, SettingGroup, SettingItem, SettingPage, Settings},
    v_flex,
};

use settings::{AppSettings, SettingsStore};

use crate::{
    AppState,
    ui::settings::{
        about::about_setting_page, general::general_setting_page, proxy::proxy_setting_page,
        update::update_setting_page,
    },
};

pub struct SettingsWindow {
    // Define fields here
    original_window: Option<WindowHandle<AppState>>,
    focus_handle: FocusHandle,
    pub group_variant: GroupBoxVariant,
    pub size: Size,
}

impl SettingsWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Initialize the window

        cx.on_window_closed(|cx| {
            if let Some(existing_window) = cx
                .windows()
                .into_iter()
                .find_map(|window| window.downcast::<SettingsWindow>())
                && cx.windows().len() == 1
            {
                cx.update_window(*existing_window, |_, window, _| {
                    window.remove_window();
                })
                .ok();
            }
        })
        .detach();

        // Initialize fields
        //   cx.set_global::<AppSettings>(AppSettings::default());

        Self {
            focus_handle: cx.focus_handle(),
            group_variant: GroupBoxVariant::Outline,
            size: Size::default(),
            original_window: None,
        }
    }

    fn setting_pages(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<SettingPage> {
        // let resettable = cx.read_global(|settings: &SettingsStore, _| settings.resettable());
        let resettable = false;

        vec![
            general_setting_page(resettable, cx),
            proxy_setting_page(resettable, cx),
            update_setting_page(resettable),
            about_setting_page(resettable),
        ]
    }
}

impl Focusable for SettingsWindow {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .child(TitleBar::new().child(div().flex().items_center().child("Settings")))
            .child(
                Settings::new("app-settings")
                    .with_size(self.size)
                    .with_group_variant(self.group_variant)
                    .pages(self.setting_pages(window, cx)),
            )
    }
}
