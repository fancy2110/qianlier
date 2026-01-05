use gpui::{App, Global, SharedString};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use settings_macros::{MergeFrom, with_fallible_options};

#[with_fallible_options]
#[derive(Debug, PartialEq, Clone, Serialize, Deserialize, JsonSchema, MergeFrom)]
pub struct AppSettings {
    pub auto_switch_theme: bool,
    pub font_family: SharedString,
    pub font_size: f64,
    pub line_height: f64,
    pub notifications_enabled: bool,
    pub resettable: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            auto_switch_theme: false,
            font_family: "Arial".into(),
            font_size: 14.0,
            line_height: 12.0,
            notifications_enabled: true,
            resettable: true,
        }
    }
}

impl Global for AppSettings {}

impl AppSettings {
    pub fn init(cx: &mut App) {
        let state = Self::default();
        cx.set_global::<AppSettings>(state);
    }

    pub fn global(cx: &App) -> &AppSettings {
        cx.global::<AppSettings>()
    }

    pub fn global_mut(cx: &mut App) -> &mut AppSettings {
        cx.global_mut::<AppSettings>()
    }
}
