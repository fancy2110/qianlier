mod fields;
mod group;
mod item;
mod page;
mod settings;

pub use fields::*;
pub use group::*;
pub use item::*;
pub use page::*;
pub use settings::*;

use gpui::App;

rust_i18n::i18n!("locales", fallback = "en");

/// Initialize the settings UI.
pub fn init(cx: &mut App) {}
