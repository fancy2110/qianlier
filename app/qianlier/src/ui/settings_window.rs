use gpui::{
    AppContext, Context, FocusHandle, Focusable, IntoElement, ParentElement, Render,
    Styled as _, Window, WindowHandle, div,
};
use gpui_component::{
    Sizable as _, Size, TitleBar,
    group_box::GroupBoxVariant,
    setting::{SettingPage, Settings},
    v_flex,
};

use crate::AppState;

pub struct SettingsWindow {
    // Define fields here
    original_window: Option<WindowHandle<AppState>>,
    focus_handle: FocusHandle,
    pub resettable: bool,
    pub size: Size,
}

impl SettingsWindow {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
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

        Self {
            focus_handle: cx.focus_handle(),
            size: Size::default(),
            resettable: false,
            original_window: None,
        }
    }

    fn setting_pages(&self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<SettingPage> {
        // let resettable = cx.read_global(|settings: &SettingsStore, _| settings.resettable());
        let resettable = false;
        vec![
            self.general_setting_page(resettable, cx),
            self.proxy_setting_page(resettable, cx),
            self.update_setting_page(resettable),
            self.about_setting_page(resettable),
            self.help_setting_page(resettable, cx),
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
                    .with_group_variant(GroupBoxVariant::Normal)
                    .pages(self.setting_pages(window, cx)),
            )
    }
}
