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

const BINDINGS: [(&str, Command); 11] = [
    ("secondary-l", Clear),
    ("secondary-s", ExportHar),
    ("secondary-enter", Start),
    ("secondary-.", Stop),
    ("secondary-1", Navigate(Route::Proxy)),
    ("secondary-2", Navigate(Route::Capture)),
    ("secondary-f", Search),
    ("secondary-shift-f", FindBody),
    ("secondary-t", ToggleTree),
    ("secondary-k", ClearSearch),
    ("secondary-r", ReplaySelected),
];

pub(super) fn bind(cx: &mut App) {
    let bindings = BINDINGS
        .into_iter()
        .filter_map(|(key, cmd)| {
            match KeyBinding::load(key, Box::new(Dispatch(cmd)), None, false, None, cx) {
                Ok(binding) => Some(binding),
                Err(_) => {
                    eprintln!("Invalid desktop shortcut {key}");
                    None
                }
            }
        })
        .collect::<Vec<_>>();
    cx.bind_keys(bindings);
}

#[derive(Clone, Copy)]
pub(super) struct State {
    pub(super) locale: Locale,
    pub(super) route: Route,
    pub(super) start: bool,
    pub(super) stop: bool,
    pub(super) exported: bool,
}

impl State {
    pub(super) fn new(locale: Locale, route: Route, status: &str, exported: bool) -> Self {
        Self {
            locale,
            route,
            start: status == "Idle" || status.starts_with("Failed"),
            stop: status == "Running",
            exported,
        }
    }

    pub(super) fn enabled(self, intent: Intent) -> bool {
        match intent {
            Dispatch(Start) => self.start,
            Dispatch(Stop) => self.stop,
            RevealExport => self.exported,
            _ => true,
        }
    }

    pub(super) fn menus(self) -> [Menu; 6] {
        let t = |en, zh| self.locale.text(en, zh);
        let item = |en, zh, cmd| {
            let intent = Dispatch(cmd);
            MenuItem::action(t(en, zh), intent).disabled(!self.enabled(intent))
        };
        [
            Menu::new("Qianlier").items([
                item("Settings", "设置", Navigate(Route::Settings)),
                MenuItem::separator(),
                MenuItem::action(t("Quit Qianlier", "退出 Qianlier"), QuitInspector),
            ]),
            Menu::new(t("File", "文件")).items([
                item("Clear Sessions", "清空会话", Clear),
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
            Menu::new(t("Capture", "抓包")).items([
                item("Start", "开始", Start),
                item("Stop", "停止", Stop),
                MenuItem::separator(),
                item("Proxy", "代理", Navigate(Route::Proxy)).checked(self.route == Route::Proxy),
                item("Capture", "抓包", Navigate(Route::Capture))
                    .checked(self.route == Route::Capture),
            ]),
            Menu::new(t("View", "显示")).items([
                item("Search", "搜索", Search),
                item("Find in Body", "查找正文", FindBody).disabled(self.route != Route::Proxy),
                item("Toggle Tree/List", "切换树形与列表", ToggleTree),
                item("Clear Search", "清空搜索", ClearSearch),
                item("Replay Selected", "重放所选请求", ReplaySelected),
            ]),
            Menu::new(t("Help", "帮助")).items([
                item("Certificate Guide", "证书指南", CertificateGuide),
                MenuItem::action(t("Open Logs Folder", "打开日志文件夹"), OpenLogs),
            ]),
        ]
    }
}
