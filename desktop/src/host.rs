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
    Start,
    Stop,
    ToggleTree,
    ClearSearch,
    ReplaySelected,
    CertificateGuide,
    Clear,
    ImportHar,
    ExportHar,
    Search,
    FindBody,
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
    HarExported(std::path::PathBuf),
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
            DesktopCommand::Start => {
                if self.status != "Running" && !self.transitioning() {
                    self.toggle(w, cx);
                }
            }
            DesktopCommand::Stop => {
                if self.status == "Running" {
                    self.toggle(w, cx);
                }
            }
            DesktopCommand::ToggleTree => self.toggle_tree(w, cx),
            DesktopCommand::ClearSearch => {
                self.query.update(cx, |q, cx| q.set_value("", w, cx));
                self.refresh(w, cx);
            }
            DesktopCommand::ReplaySelected => self.replay_selected(w, cx),
            DesktopCommand::CertificateGuide => {
                self.navigate(Route::Devices, w, cx);
                let prompt=w.prompt(PromptLevel::Info,
                    self.t("HTTPS certificate guide","HTTPS 证书引导"),
                    Some(self.t("Use Devices to export the public Qianlier root certificate. Verify the certificate before granting trust on a test device. Remove trust after debugging. Never share the private key.",
                    "在设备页导出 Qianlier 根证书。核对证书后，仅在测试设备上授予信任。调试完成后移除信任，勿分享私钥。")),
                    &[self.t("Close","关闭")],cx);
                cx.spawn(async move |_, _| {
                    if let Err(e) = prompt.await {
                        eprintln!("Guide closed: {e}")
                    }
                })
                .detach();
            }
            DesktopCommand::Clear => self.clear_sessions(w, cx),
            DesktopCommand::ImportHar => self.har(true, w, cx),
            DesktopCommand::ExportHar => self.har(false, w, cx),
            DesktopCommand::FindBody => self.find_body(w, cx),
            DesktopCommand::Search => {
                if !matches!(self.route, Route::Proxy | Route::Capture) {
                    self.navigate(Route::Proxy, w, cx)
                }
                self.reveal_search(cx);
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
        self.patch_settings_with(w, cx, edit, |_, _| {});
    }

    // Completion belongs to the initiating form. Other notifications may
    // arrive between dispatch and the result of this particular write.
    pub(super) fn patch_settings_with(
        &self,
        w: &Window,
        cx: &Context<Self>,
        edit: impl FnOnce(&mut DaoSettings) -> Job<()> + Send + 'static,
        complete: impl FnOnce(&mut Self, Option<String>) + 'static,
    ) {
        let b = self.backend.clone();
        let patch = async move {
            let result = commands::settings::patch_settings(&b.state, edit).await?;
            Ok::<_, String>((
                commands::settings::get_settings(&b.state).await?,
                result.restart_required,
            ))
        };
        self.run(
            w,
            cx,
            async move { Ok(patch.await) },
            move |s, outcome, w, cx| {
                complete(s, outcome.as_ref().err().cloned());
                let (settings, restart_required) = match outcome {
                    Ok(value) => value,
                    Err(error) => {
                        cx.emit(WorkspaceEvent::Notice(error.clone()));
                        w.push_notification(error, cx);
                        return;
                    }
                };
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
