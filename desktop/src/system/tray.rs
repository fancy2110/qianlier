//! AppKit objects stay on the GPUI thread. The process-wide callbacks only send intents.
use super::{Intent, menu::State};
use gpui_kit::{App, Task};
use objc2::MainThreadMarker;
use objc2_app_kit::NSBitmapImageRep;
use objc2_foundation::NSData;
use qianlier_desktop::{DesktopCommand, Route};
use tokio::sync::mpsc;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

pub(super) struct Tray {
    _icon: TrayIcon,
    _events: Task<()>,
    toggle: MenuItem,
    start: MenuItem,
    stop: MenuItem,
    settings: MenuItem,
    quit: MenuItem,
}

#[derive(Debug, PartialEq)]
enum Event {
    Show,
    Toggle,
    Command(DesktopCommand),
    Quit,
}

fn action(id: &str) -> Option<Event> {
    match id {
        "ql.visibility" => Some(Event::Toggle),
        "ql.start" => Some(Event::Command(DesktopCommand::Start)),
        "ql.stop" => Some(Event::Command(DesktopCommand::Stop)),
        "ql.settings" => Some(Event::Command(DesktopCommand::Navigate(Route::Settings))),
        "ql.quit" => Some(Event::Quit),
        _ => None,
    }
}

// tray-icon installs a single 18 pt template. Give AppKit the designer's
// native 2x bitmap too, so it can switch scales without resampling.
fn add_retina_representation(icon: &TrayIcon) -> Result<(), Box<dyn std::error::Error>> {
    let main = MainThreadMarker::new().ok_or("Tray requires the main thread")?;
    let button = icon
        .ns_status_item()
        .and_then(|item| item.button(main))
        .ok_or("Missing status bar button")?;
    let image = button.image().ok_or("Missing tray template")?;
    let data = NSData::with_bytes(include_bytes!("tray-template@2x.png"));
    let rep = NSBitmapImageRep::imageRepWithData(&data).ok_or("Invalid 2x tray template")?;
    rep.setSize(image.size());
    image.addRepresentation(&rep);
    button.setImage(Some(&image));
    Ok(())
}

impl Tray {
    pub(super) fn new(cx: &mut App) -> Result<Self, Box<dyn std::error::Error>> {
        let image = image::load_from_memory(include_bytes!("tray-template.png"))?.into_rgba8();
        let (width, height) = image.dimensions();
        let icon = Icon::from_rgba(image.into_raw(), width, height)?;
        let item = |id| MenuItem::with_id(id, "", true, None);
        let toggle = item("ql.visibility");
        let start = item("ql.start");
        let stop = item("ql.stop");
        let settings = item("ql.settings");
        let quit = item("ql.quit");
        let menu = Menu::with_items(&[
            &toggle,
            &PredefinedMenuItem::separator(),
            &start,
            &stop,
            &PredefinedMenuItem::separator(),
            &settings,
            &quit,
        ])?;
        let icon = TrayIconBuilder::new()
            .with_icon(icon)
            .with_icon_as_template(true)
            .with_tooltip("Qianlier")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        add_retina_representation(&icon)?;
        let (tx, mut rx) = mpsc::unbounded_channel();
        let clicks = tx.clone();
        let tray_id = icon.id().clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                id,
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
                && id == tray_id
                && clicks.send(Event::Show).is_err()
            {
                eprintln!("Tray window unavailable");
            }
        }));
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if let Some(action) = action(event.id().as_ref())
                && tx.send(action).is_err()
            {
                eprintln!("Tray command unavailable");
            }
        }));
        let events = cx.spawn(async move |cx| {
            while let Some(event) = rx.recv().await {
                cx.update(|cx| match event {
                    Event::Show => super::show(false, cx),
                    Event::Toggle => super::show(true, cx),
                    Event::Command(cmd) => {
                        if matches!(cmd, DesktopCommand::Navigate(_)) {
                            super::show(false, cx);
                        }
                        super::perform(Intent::Dispatch(cmd), super::Source::Tray, cx);
                    }
                    Event::Quit => cx.quit(),
                });
            }
        });
        Ok(Self {
            _icon: icon,
            _events: events,
            toggle,
            start,
            stop,
            settings,
            quit,
        })
    }

    pub(super) fn sync(&self, state: State) {
        let t = |en, zh| state.locale.text(en, zh);
        self.toggle
            .set_text(t("Show/Hide Qianlier", "显示或隐藏 Qianlier"));
        self.start.set_text(t("Start", "开始"));
        self.start.set_enabled(state.start);
        self.stop.set_text(t("Stop", "停止"));
        self.stop.set_enabled(state.stop);
        self.settings.set_text(t("Settings", "设置"));
        self.quit.set_text(t("Quit Qianlier", "退出 Qianlier"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_named_tray_entries_dispatch() {
        assert_eq!(
            action("ql.start"),
            Some(Event::Command(DesktopCommand::Start))
        );
        assert_eq!(
            action("ql.stop"),
            Some(Event::Command(DesktopCommand::Stop))
        );
        assert_eq!(
            action("ql.settings"),
            Some(Event::Command(DesktopCommand::Navigate(Route::Settings)))
        );
        assert_eq!(action("ql.visibility"), Some(Event::Toggle));
        assert_eq!(action("ql.quit"), Some(Event::Quit));
        assert_eq!(action("quit"), None);
    }
}
