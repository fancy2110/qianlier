use crate::{CloseInspector, QuitInspector};
use gpui_kit::{Action, App, KeyBinding, Menu, MenuItem, OsAction, component::input};
use qianlier_desktop::{DesktopCommand as Command, Locale, Route};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Action)]
#[action(namespace = qianlier, no_json)]
pub(super) enum Intent {
    Dispatch(Command),
    OpenLogs,
    RevealExport,
}

use Command::*;
use Intent::*;

const TREE_SHORTCUT: &str = "secondary-t";
const BINDINGS: [(&str, Command); 11] = [
    ("secondary-l", Clear),
    ("secondary-s", ExportHar),
    ("secondary-enter", Start),
    ("secondary-.", Stop),
    ("secondary-1", Navigate(Route::Proxy)),
    ("secondary-2", Navigate(Route::Capture)),
    ("secondary-f", Search),
    ("secondary-shift-f", FindBody),
    (TREE_SHORTCUT, ToggleTree),
    ("secondary-k", ClearSearch),
    ("secondary-r", ReplaySelected),
];

fn binding(key: &str, cmd: Command, cx: &App) -> Option<KeyBinding> {
    match KeyBinding::load(key, Box::new(Dispatch(cmd)), None, false, None, cx) {
        Ok(binding) => Some(binding),
        Err(_) => {
            eprintln!("Invalid desktop shortcut {key}");
            None
        }
    }
}

pub(super) fn bind(cx: &mut App) {
    let bindings = BINDINGS
        .into_iter()
        .filter_map(|(key, cmd)| binding(key, cmd, cx))
        .collect::<Vec<_>>();
    cx.bind_keys(bindings);
}

fn sync_tree_shortcut(enabled: bool, cx: &mut App) {
    let keys = cx.key_bindings();
    let action = Dispatch(ToggleTree);
    if keys.borrow().bindings_for_action(&action).next().is_some() == enabled {
        return;
    }
    if enabled {
        if let Some(shortcut) = binding(TREE_SHORTCUT, ToggleTree, cx) {
            cx.bind_keys([shortcut]);
        }
    } else {
        // GPUI 0.3 has no single-binding removal. Preserve every other binding
        // in order, including input contexts, before AppKit reads the keymap.
        let remaining = keys
            .borrow()
            .bindings()
            .filter(|key| !key.action().partial_eq(&action))
            .cloned()
            .collect::<Vec<_>>();
        cx.clear_key_bindings();
        cx.bind_keys(remaining);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct State {
    pub(super) locale: Locale,
    pub(super) route: Route,
    pub(super) start: bool,
    pub(super) replay: bool,
    pub(super) toggle_tree: bool,
    pub(super) stop: bool,
    pub(super) exported: bool,
}

impl State {
    pub(super) fn new(
        locale: Locale,
        route: Route,
        status: &str,
        can_toggle: bool,
        exported: bool,
    ) -> Self {
        Self {
            locale,
            route,
            replay: false,
            toggle_tree: route == Route::Proxy,
            start: can_toggle && (status == "Idle" || status.starts_with("Failed")),
            stop: can_toggle && status == "Running",
            exported,
        }
    }

    pub(super) fn enabled(self, intent: Intent) -> bool {
        match intent {
            Dispatch(Start) => self.start,
            Dispatch(Stop) => self.stop,
            Dispatch(FindBody) => self.route == Route::Proxy,
            Dispatch(ToggleTree) => self.toggle_tree,
            RevealExport => self.exported,
            _ => true,
        }
    }

    pub(super) fn set_menus(self, cx: &mut App) {
        sync_tree_shortcut(self.toggle_tree, cx);
        let t = |en, zh| self.locale.text(en, zh);
        let file = t("File", "文件");
        let capture = t("Capture", "抓包");
        let view = t("View", "显示");
        let start = if self.replay {
            t("Send edited", "发送修改稿")
        } else {
            t("Start", "开始")
        };
        let item = |en, zh, cmd| {
            let intent = Dispatch(cmd);
            MenuItem::action(t(en, zh), intent).disabled(!self.enabled(intent))
        };
        cx.set_menus([
            Menu::new("Qianlier").items([
                item("Settings", "设置", Navigate(Route::Settings)),
                MenuItem::separator(),
                MenuItem::action(t("Quit Qianlier", "退出 Qianlier"), QuitInspector),
            ]),
            Menu::new(file).items([
                item("Clear sessions and packets…", "清空会话与数据包…", Clear),
                MenuItem::separator(),
                item("Import HAR…", "导入 HAR…", ImportHar),
                item("Export HAR…", "导出 HAR…", ExportHar),
                MenuItem::action(
                    t("Show Last Export in Folder", "在文件夹中显示上次导出"),
                    RevealExport,
                )
                .disabled(!self.exported),
                MenuItem::separator(),
                MenuItem::action(t("Close Window", "关闭窗口"), CloseInspector),
            ]),
            Menu::new(t("Edit", "编辑")).items([
                MenuItem::os_action(t("Undo", "撤销"), input::Undo, OsAction::Undo),
                MenuItem::os_action(t("Redo", "重做"), input::Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action(t("Cut", "剪切"), input::Cut, OsAction::Cut),
                MenuItem::os_action(t("Copy", "复制"), input::Copy, OsAction::Copy),
                MenuItem::os_action(t("Paste", "粘贴"), input::Paste, OsAction::Paste),
                MenuItem::os_action(
                    t("Select All", "全选"),
                    input::SelectAll,
                    OsAction::SelectAll,
                ),
            ]),
            Menu::new(capture).items([
                MenuItem::action(start, Dispatch(Start)).disabled(!self.start && !self.replay),
                item("Stop", "停止", Stop),
                MenuItem::separator(),
                item("Proxy", "代理", Navigate(Route::Proxy)).checked(self.route == Route::Proxy),
                item("Capture", "抓包", Navigate(Route::Capture))
                    .checked(self.route == Route::Capture),
            ]),
            Menu::new(view).items([
                item("Search", "搜索", Search),
                item("Find in Body", "查找正文", FindBody),
                if self.toggle_tree {
                    item("Toggle Tree/List", "切换树形与列表", ToggleTree)
                } else {
                    item(
                        "Toggle Tree/List (Proxy sessions only)",
                        "切换树形与列表（仅限代理会话列表）",
                        ToggleTree,
                    )
                },
                item("Clear Search", "清空搜索", ClearSearch),
                item("Replay Selected", "重放所选请求", ReplaySelected),
            ]),
            Menu::new(t("Help", "帮助")).items([
                item("Certificate Guide", "证书指南", CertificateGuide),
                MenuItem::action(t("Open Logs Folder", "打开日志文件夹"), OpenLogs),
            ]),
        ]);
        #[cfg(target_os = "macos")]
        if !cx.is_test() {
            configure_appkit(file, capture, view, start);
        }
    }
}

pub(super) fn is_composing(window: &mut gpui_kit::Window, cx: &mut App) -> bool {
    use gpui_kit::component::{WindowExt, input::AnyInputState};

    match window.focused_input(cx) {
        Some(AnyInputState::Input(field)) => field.read(cx).is_composing(),
        Some(AnyInputState::Textarea(field)) => field.read(cx).is_composing(),
        Some(AnyInputState::Editor(field)) => field.read(cx).is_composing(),
        Some(AnyInputState::Otp(_)) | None => false,
    }
}

#[cfg(target_os = "macos")]
fn configure_appkit(file: &str, capture: &str, view: &str, start: &str) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{NSString, ns_string};

    let Some(bar) =
        MainThreadMarker::new().and_then(|main| NSApplication::sharedApplication(main).mainMenu())
    else {
        return;
    };
    // AppKit revalidates the shared Intent handler, losing per-command disabled
    // states. Keep the workspace's flags on these menus and leave Edit to AppKit.
    for title in [file, capture, view] {
        let Some(menu) = bar
            .itemWithTitle(&NSString::from_str(title))
            .and_then(|item| item.submenu())
        else {
            continue;
        };
        menu.setAutoenablesItems(false);
        // GPUI 0.3.0 passes its key name through literally. Change only the
        // native equivalent on each rebuild, keeping the GPUI action and mask.
        if title == capture
            && let Some(item) = menu.itemWithTitle(&NSString::from_str(start))
            && item.keyEquivalent().isEqualToString(ns_string!("enter"))
        {
            item.setKeyEquivalent(ns_string!("\r"));
        }
    }
}
