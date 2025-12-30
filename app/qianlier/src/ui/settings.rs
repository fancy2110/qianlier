use gpui::{App, AppContext, Context, IntoElement, ParentElement, Render, Window, div};
use gpui_component::v_flex;

pub struct SettingsWindow {
    // Define fields here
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

        //
        //
        SettingsWindow {
            // Initialize fields
        }
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex().child(div().child("SettingsWindow"))
    }
}
