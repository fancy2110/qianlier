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
    SettingsSaved {
        restart_required: bool,
    },
    ServiceChanged(String),
    Breakpoint {
        id: String,
    },
    Notice(String),
    Dropped(u64),
    /// Stage, generation and recovery status with an optional opaque copy ticket.
    ClearFinished(qianlier::model::traffic::ClearResult),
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
    /// An empty Proxy sessions list still has a layout. Network tools replace it.
    pub fn can_toggle_tree(&self) -> bool {
        self.route == Route::Proxy
            && !self.in_network_tool()
            && !self.inspector_modal()
            && !self.system_confirming()
    }
    pub fn dispatch(&mut self, action: DesktopCommand, w: &mut Window, cx: &mut Context<Self>) {
        if self.inspector_modal() || w.has_active_dialog(cx) || self.system_confirming() {
            return;
        }
        if self.in_network_tool() {
            match action {
                DesktopCommand::ReplaySelected | DesktopCommand::FindBody => return,
                DesktopCommand::Search if self.network_search(w, cx) => return,
                _ => {}
            }
        }
        match action {
            DesktopCommand::Navigate(route) => self.navigate(route, w, cx),
            DesktopCommand::Toggle => self.toggle_proxy(w, cx),
            DesktopCommand::Start => {
                if self.status != "Running" && !self.transitioning() {
                    self.toggle_proxy(w, cx);
                }
            }
            DesktopCommand::Stop => {
                if self.status == "Running" {
                    self.toggle_proxy(w, cx);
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
        self.patch_settings_in(w, cx, edit, move |s, outcome, _, _| {
            complete(s, outcome.err());
        });
    }

    pub(super) fn patch_settings_in(
        &self,
        w: &Window,
        cx: &Context<Self>,
        edit: impl FnOnce(&mut DaoSettings) -> Job<()> + Send + 'static,
        complete: impl FnOnce(&mut Self, Job<DaoSettings>, &mut Window, &mut Cx) + 'static,
    ) {
        self.write_settings(w, cx, true, edit, complete);
    }

    pub(super) fn write_settings(
        &self,
        w: &Window,
        cx: &Context<Self>,
        notify_restart: bool,
        edit: impl FnOnce(&mut DaoSettings) -> Job<()> + Send + 'static,
        complete: impl FnOnce(&mut Self, Job<DaoSettings>, &mut Window, &mut Cx) + 'static,
    ) {
        let backend = self.backend.clone();
        let write = self.runtime.spawn(async move {
            commands::settings::commit_settings_patch(&backend.state, edit).await
        });
        let backend = self.backend.clone();
        cx.spawn_in(w, async move |this, cx| {
            let outcome = write.await.map_err(|e| e.to_string()).and_then(|v| v);
            // Writes may finish out of order. Only the initiating form uses its
            // own result. Read the live pair on the foreground executor with
            // no yield before publication, including after a stale edit failed.
            let (settings, restart_required) =
                commands::settings::settings_for_display(&backend.state).await;
            if let Err(error) = this.update_in(cx, |s, w, cx| {
                s.settings = settings;
                let error = outcome.as_ref().err().cloned();
                complete(s, outcome, w, cx);
                cx.notify();
                if let Some(error) = error {
                    s.failure(s.t("Couldn’t save settings", "保存设置失败"), error, w, cx);
                    return;
                }
                cx.emit(WorkspaceEvent::SettingsSaved { restart_required });
                if notify_restart && restart_required {
                    w.push_notification(
                        s.t(
                            "Saved. Restart the proxy to apply changes.",
                            "已保存，重启代理后生效。",
                        ),
                        cx,
                    );
                }
            }) {
                eprintln!("Window closed: {error}");
            }
        })
        .detach();
    }
}
