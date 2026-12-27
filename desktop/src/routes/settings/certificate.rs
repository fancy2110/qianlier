use super::*;
use commands::ca::{self, CaStatus};
use proxy::ca::{RootCa, read_public_cert};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Action {
    Check,
    Install,
    Remove,
    Rotate,
}

#[derive(Default)]
pub(super) struct Certificate {
    pub(super) status: Option<CaStatus>,
    public: Option<Vec<u8>>,
    pub(super) busy: bool,
    #[cfg(test)]
    pub(super) source: Option<PathBuf>,
    pub(super) error: Option<String>,
    #[cfg(test)]
    pub(super) fake: Option<Arc<dyn Fn(Action) -> Job<CaStatus> + Send + Sync>>,
}

// A displayed certificate never grants permission to export or trust a
// replacement. Only the shared public reader can supply the bytes.
fn public(source: &Path) -> Job<Option<Vec<u8>>> {
    match read_public_cert(source) {
        Ok(pem) => Ok(Some(pem)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

pub(super) fn export(source: &Path, target: &Path, displayed: &[u8], locale: Locale) -> Job<()> {
    let pem = read_public_cert(source).map_err(|e| e.to_string())?;
    if pem != displayed {
        return Err(changed(locale));
    }
    let mut file = std::fs::File::create_new(target).map_err(|e| e.to_string())?;
    file.write_all(&pem).map_err(|e| e.to_string())
}

fn changed(locale: Locale) -> String {
    locale
        .text(
            "Certificate changed. Check trust again.",
            "证书已变化，请重新验证信任状态。",
        )
        .into()
}

async fn execute(b: Arc<Backend>, action: Action) -> Job<CaStatus> {
    let state = &b.state;
    match action {
        Action::Check => {}
        Action::Install => {
            ca::install_ca_trust(state).await?;
        }
        Action::Remove => {
            ca::uninstall_ca_trust(state).await?;
        }
        Action::Rotate => {
            ca::reset_root_ca(state).await?;
        }
    }
    ca::get_ca_status(state).await
}

impl Certificate {
    fn source(&self) -> PathBuf {
        #[cfg(test)]
        if let Some(source) = self.source.as_ref() {
            return source.clone();
        }
        RootCa::default_cert_path()
    }

    pub(super) fn refresh(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        Self::run(s, Action::Check, w, cx);
    }

    fn run(s: &mut Workspace, action: Action, w: &mut Window, cx: &mut Cx) {
        let panel = &mut s.pages.settings.certificate;
        if panel.busy {
            return;
        }
        panel.busy = true;
        panel.error = None;
        let source = panel.source();
        let displayed = panel.public.clone();
        #[cfg(test)]
        let fake = panel.fake.clone();
        let b = s.backend.clone();
        let locale = s.locale();
        s.run(
            w,
            cx,
            async move {
                let result = async {
                    let before = public(&source)?;
                    if action != Action::Check && displayed != before {
                        return Err(changed(locale));
                    }
                    let status = {
                        #[cfg(test)]
                        if let Some(fake) = fake {
                            fake(action)?
                        } else {
                            execute(b, action).await?
                        }
                        #[cfg(not(test))]
                        execute(b, action).await?
                    };
                    let after = public(&source)?;
                    if after.is_some() != status.exists
                        || (action == Action::Check && before != after)
                    {
                        return Err(changed(locale));
                    }
                    Ok((status, after))
                }
                .await;
                Ok(result)
            },
            move |s, result, w, cx| {
                let panel = &mut s.pages.settings.certificate;
                panel.busy = false;
                match result {
                    Ok((status, pem)) => {
                        panel.public = pem;
                        panel.status = Some(status);
                        s.resolve(Fault::Certificate, w, cx);
                        if action == Action::Rotate {
                            w.push_notification(
                                s.t(
                                    "New certificate generated. Install it to trust it.",
                                    "已生成新证书，需要重新安装才能信任。",
                                ),
                                cx,
                            );
                        }
                    }
                    Err(error) => {
                        panel.status = None;
                        panel.public = None;
                        panel.error = Some(error.clone());
                        let title = match action {
                            Action::Check => {
                                s.t("Couldn’t check certificate trust", "无法检查证书信任状态")
                            }
                            Action::Install => {
                                s.t("Couldn’t trust the certificate", "信任证书失败")
                            }
                            Action::Remove => s.t("Couldn’t remove trust", "移除证书信任失败"),
                            Action::Rotate => {
                                s.t("Couldn’t replace the certificate", "更换证书失败")
                            }
                        };
                        if action == Action::Check {
                            s.observe_fault(
                                Issue::new(Fault::Certificate, title).detail(safe_reason(&error)),
                                w,
                                cx,
                            );
                            cx.emit(WorkspaceEvent::Notice(error));
                        } else {
                            s.failure(title, error, w, cx);
                        }
                    }
                }
            },
        );
        cx.notify();
    }

    fn save_public(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        if s.pages.settings.certificate.busy {
            return;
        }
        let Some(displayed) = s.pages.settings.certificate.public.clone() else {
            return;
        };
        let source = s.pages.settings.certificate.source();
        let locale = s.locale();
        s.pages.settings.certificate.busy = true;
        let reply = cx.prompt_for_new_path(
            &dirs::download_dir().unwrap_or_default(),
            Some("root-ca.pem"),
        );
        s.run(
            w,
            cx,
            async move {
                let result = async {
                    let Some(target): Option<PathBuf> = reply
                        .await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())?
                    else {
                        return Ok(false);
                    };
                    tokio::task::spawn_blocking(move || {
                        export(&source, &target, &displayed, locale)
                    })
                    .await
                    .map_err(|e| e.to_string())??;
                    Ok(true)
                }
                .await;
                Ok(result)
            },
            |s, result, w, cx| {
                s.pages.settings.certificate.busy = false;
                match result {
                    Ok(true) => w.push_notification(
                        s.t("Public certificate exported", "已导出公开证书"),
                        cx,
                    ),
                    Ok(false) => {}
                    Err(e) => {
                        s.failure(s.t("Certificate export failed", "导出证书失败"), e, w, cx);
                        Self::refresh(s, w, cx);
                    }
                }
            },
        );
        cx.notify();
    }

    fn confirm(s: &Workspace, action: Action, w: &mut Window, cx: &mut Cx) {
        let (title, detail, verb) = match action {
            Action::Install => (
                s.t("Trust the Qianlier root?", "信任 Qianlier 根证书？"),
                s.t(
                    "This trusts the root in your login keychain and generates it if missing. Inspection still requires a listed host and matching SNI.",
                    "将在登录钥匙串中信任根证书，如缺失则先生成。仅监听名单内且 SNI 匹配的主机。",
                ),
                s.t("Install and trust", "安装并信任"),
            ),
            Action::Remove => (
                s.t("Remove trust?", "移除信任？"),
                s.t(
                    "The login keychain certificate will be removed. Local certificate files remain.",
                    "将从登录钥匙串移除证书。本地证书文件会保留。",
                ),
                s.t("Remove trust", "移除信任"),
            ),
            Action::Rotate => (
                s.t("Replace the root certificate?", "更换根证书？"),
                s.t(
                    "This removes trust and permanently replaces the current identity. Reinstall the new root on each test device.",
                    "将移除信任并永久替换现有证书和密钥。测试设备需要重新安装证书。",
                ),
                s.t("Replace root", "更换根证书"),
            ),
            Action::Check => return,
        };
        let cancel = s.t("Cancel", "取消");
        let owner = cx.weak_entity();
        w.open_alert_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            dialog
                .confirm()
                .title(title)
                .description(detail)
                .ok_text(verb)
                .cancel_text(cancel)
                .ok_variant(if action == Action::Install {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Danger
                })
                .on_ok(move |_, w, cx| {
                    if let Some(owner) = owner.upgrade() {
                        owner.update(cx, |s, cx| Self::run(s, action, w, cx));
                    }
                    true
                })
        });
    }

    pub(super) fn render(&self, s: &Workspace, cx: &mut Cx) -> Div {
        let status = self.status.as_ref();
        let exists = status.is_some_and(|v| v.exists);
        let supported = status.is_some_and(|v| v.platform_supported);
        let active = s.status == "Running" || s.transitioning();
        let verdict = match status {
            _ if self.busy => s.t("Working…", "处理中…"),
            None => s.t("Status unavailable", "无法获取状态"),
            Some(v) if !v.exists => s.t("No local certificate", "尚未生成证书"),
            Some(v) if !v.platform_supported => s.t("Verify trust manually", "请手动验证信任状态"),
            Some(v) if v.trusted => s.t("Trusted", "已信任"),
            Some(_) => s.t("Not trusted", "未信任"),
        };
        let mut controls = h_flex().gap_2().flex_wrap().child(
            Button::new("ca-export")
                .ghost()
                .small()
                .label(s.t("Export certificate…", "导出证书…"))
                .disabled(self.busy || !exists)
                .on_click(cx.listener(|s, _, w, cx| Self::save_public(s, w, cx))),
        );
        if supported {
            for (action, id, label, disabled) in [
                (
                    Action::Install,
                    "ca-install",
                    s.t("Install and trust…", "安装并信任…"),
                    status.is_some_and(|v| v.trusted),
                ),
                (
                    Action::Remove,
                    "ca-remove",
                    s.t("Remove trust…", "移除信任…"),
                    !exists,
                ),
                (
                    Action::Rotate,
                    "ca-rotate",
                    s.t("Replace root…", "更换根证书…"),
                    active || !exists,
                ),
            ] {
                controls = controls.child(
                    Button::new(id)
                        .small()
                        .when(action != Action::Install, |b| b.ghost())
                        .label(label)
                        .disabled(self.busy || disabled)
                        .on_click(cx.listener(move |s, _, w, cx| Self::confirm(s, action, w, cx))),
                );
            }
        }
        let guidance = s.t(
            "Trust only for authorized tests. Remove trust afterwards. Export writes the existing public PEM to a new file.",
            "仅限授权测试，结束后移除信任。仅导出已有公开证书，须新建文件。",
        );
        let clients = s.t(
            "Safari and system clients use login keychain trust. OpenSSL clients may need the public PEM via SSL_CERT_FILE or NODE_EXTRA_CA_CERTS.",
            "登录钥匙串信任适用于 Safari 等系统客户端。OpenSSL 客户端可能需要通过 SSL_CERT_FILE 或 NODE_EXTRA_CA_CERTS 指定公开 PEM。",
        );
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(heading(s.t("Qianlier root", "Qianlier 根证书")))
                    .child(
                        div()
                            .when(status.is_some_and(|v| v.trusted), |v| {
                                v.text_color(cx.theme().success)
                            })
                            .child(verdict),
                    )
                    .child(div().flex_1())
                    .child(
                        button("ca-check", s.t("Verify trust", "验证信任"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, w, cx| Self::refresh(s, w, cx))),
                    ),
            )
            .when_some(status.filter(|v| v.exists), |v, cert| {
                v.child(
                    hint(cert.path.clone(), cx).font_family(cx.theme().mono_font_family.clone()),
                )
            })
            .child(controls)
            .when(active, |v| {
                v.child(hint(
                    s.t(
                        "Stop the service before replacing the root.",
                        "请先停止服务再更换根证书。",
                    ),
                    cx,
                ))
            })
            .child(
                section(cx)
                    .child(hint(guidance, cx))
                    .child(hint(clients, cx)),
            )
    }
}
