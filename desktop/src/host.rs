use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Proxy,
    Capture,
    Breakpoints,
    Rewrite,
    Scripts,
    Devices,
    Settings,
    Vpn,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopCommand {
    Navigate(Route),
    Toggle,
    Clear,
    ImportHar,
    ExportHar,
    Search,
    Refresh,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceEvent {
    Navigated(Route),
    LocaleChanged(Locale),
    SettingsSaved { restart_required: bool },
    ServiceChanged(String),
    Breakpoint { id: String },
    Notice(String),
    Dropped(u64),
    Cleared,
}
impl EventEmitter<WorkspaceEvent> for Workspace {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locale {
    En,
    ZhCn,
}
impl Locale {
    pub fn text<'a>(self, en: &'a str, zh: &'a str) -> &'a str {
        match self {
            Self::En => en,
            Self::ZhCn => zh,
        }
    }
}
impl Workspace {
    pub fn locale(&self) -> Locale {
        if self.chinese {
            Locale::ZhCn
        } else {
            Locale::En
        }
    }
    pub fn route(&self) -> Route {
        self.route
    }
    pub fn status(&self) -> &str {
        &self.status
    }
    pub fn settings(&self) -> &DaoSettings {
        &self.settings
    }
    pub fn dispatch(&mut self, action: DesktopCommand, w: &mut Window, cx: &mut Context<Self>) {
        match action {
            DesktopCommand::Navigate(route) => self.navigate(route, w, cx),
            DesktopCommand::Toggle => self.toggle(w, cx),
            DesktopCommand::Clear => self.clear_sessions(w, cx),
            DesktopCommand::ImportHar => self.har(true, w, cx),
            DesktopCommand::ExportHar => self.har(false, w, cx),
            DesktopCommand::Search => {
                if !matches!(self.route, Route::Proxy | Route::Capture) {
                    self.navigate(Route::Proxy, w, cx)
                }
                w.focus(&self.query.focus_handle(cx), cx)
            }
            DesktopCommand::Refresh => {
                self.enter(w, cx);
                self.refresh(w, cx)
            }
        }
    }
    /// Merge owned fields into the latest settings and publish the applied snapshot.
    /// Validation and save failures leave the form and persisted settings intact.
    pub fn patch_settings(
        &self,
        w: &Window,
        cx: &Context<Self>,
        edit: impl FnOnce(&mut DaoSettings) -> Result<(), String> + Send + 'static,
    ) {
        let b = self.backend.clone();
        self.run(
            w,
            cx,
            async move {
                let result = commands::settings::patch_settings(&b.state, edit).await?;
                Ok((
                    commands::settings::get_settings(&b.state).await?,
                    result.restart_required,
                ))
            },
            |s, (settings, restart_required), w, cx| {
                s.settings = settings;
                cx.emit(WorkspaceEvent::SettingsSaved { restart_required });
                w.push_notification(
                    if restart_required {
                        s.t(
                            "Saved. Restart the proxy to apply changes.",
                            "已保存，重启代理后生效。",
                        )
                    } else {
                        s.t("Saved", "已保存")
                    },
                    cx,
                )
            },
        );
    }
}
