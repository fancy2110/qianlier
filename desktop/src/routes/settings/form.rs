use super::*;
use gpui_kit::component::form::{field, h_form, v_form};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HttpsApplyState {
    ProxyStopped,
    RuntimeUnknown,
    HostListsDiffer,
    HostListMatches { other_restart_pending: bool },
}

fn https_apply_state(
    running: bool,
    saved_hosts: &[String],
    runtime_hosts: Option<&HashSet<String>>,
    restart_required: bool,
) -> HttpsApplyState {
    if !running {
        return HttpsApplyState::ProxyStopped;
    }
    let Some(runtime_hosts) = runtime_hosts else {
        return HttpsApplyState::RuntimeUnknown;
    };
    let saved_hosts: HashSet<_> = saved_hosts.iter().map(String::as_str).collect();
    let runtime_hosts: HashSet<_> = runtime_hosts.iter().map(String::as_str).collect();
    if saved_hosts == runtime_hosts {
        HttpsApplyState::HostListMatches {
            other_restart_pending: restart_required,
        }
    } else {
        HttpsApplyState::HostListsDiffer
    }
}

/// A field's reader and writer are paired at declaration. A stale form must
/// never replace a newer rule, mode, host, hidden value or another field.
#[derive(Clone, Copy)]
struct Field {
    id: &'static str,
    en: &'static str,
    zh: &'static str,
    read: fn(&DaoSettings) -> u64,
    write: fn(&mut DaoSettings, u64) -> Option<()>,
    limit: Option<u64>,
}

macro_rules! number {
    ($key:ident, $en:literal, $zh:literal, $max:expr $(, $default:literal)?) => {
        Field {
            id: stringify!($key),
            en: $en,
            zh: $zh,
            limit: Some($max),
            read: |s| s.$key$(.unwrap_or($default))? as u64,
            write: |s, v| {
                s.$key = number!(@value v $(, $default)?);
                Some(())
            },
        }
    };
    (@value $v:ident) => { $v.try_into().ok()? };
    (@value $v:ident,$default:literal) => { Some($v.try_into().ok()?) };
}
macro_rules! flag {
    ($key:ident,$en:literal,$zh:literal) => {
        Field {
            id: stringify!($key),
            en: $en,
            zh: $zh,
            limit: None,
            read: |s| u64::from(s.$key),
            write: |s, v| {
                s.$key = v != 0;
                Some(())
            },
        }
    };
}

const CONNECTION: &[Field] = &[
    number!(http_port, "HTTP port", "HTTP 端口", 65535, 8080),
    number!(https_port, "HTTPS port", "HTTPS 端口", 65535, 8443),
    number!(
        max_clients,
        "Client limit",
        "最大客户端数",
        usize::MAX as u64
    ),
    number!(
        max_concurrent_streams,
        "HTTP/2 streams",
        "HTTP/2 并发流数",
        u32::MAX as u64
    ),
    // The server adds one second to the keepalive timeout.
    number!(
        proxy_idle_timeout_secs,
        "Proxy timeout (s)",
        "代理超时（秒）",
        u64::MAX - 1
    ),
    number!(
        upstream_idle_timeout_secs,
        "Upstream keepalive (s)",
        "上游保活（秒）",
        u64::MAX - 1
    ),
    flag!(keepalive, "Keep connections alive", "保持连接"),
];
const STORAGE: &[Field] = &[
    flag!(
        capture_body,
        "Capture request and response bodies",
        "记录请求和响应正文"
    ),
    number!(
        max_body_capture_size,
        "Body limit (bytes)",
        "正文上限（字节）",
        usize::MAX as u64
    ),
    flag!(
        full_persistence,
        "Save full sessions to disk",
        "将完整会话保存到磁盘"
    ),
    flag!(
        body_spill_enabled,
        "Cache evicted bodies on disk",
        "在磁盘缓存移出内存的正文"
    ),
    flag!(
        storage_enabled,
        "Use the proxy database with full persistence",
        "完整持久化时使用代理数据库"
    ),
    number!(
        storage_retention_days,
        "Database retention (days)",
        "数据库保留天数",
        u32::MAX as u64
    ),
];

#[derive(Clone, Copy)]
struct Change {
    field: Field,
    before: u64,
    after: u64,
}

fn apply(settings: &mut DaoSettings, changes: &[Change], locale: Locale) -> Job<()> {
    for change in changes {
        let field = change.field;
        let current = (field.read)(settings);
        if current != change.before && current != change.after {
            return Err(format!(
                "{} · {}",
                locale.text(field.en, field.zh),
                locale.text(
                    "Changed elsewhere. Reload and edit again.",
                    "已在别处修改，请重新载入后再编辑。"
                )
            ));
        }
        (field.write)(settings, change.after)
            .ok_or_else(|| locale.text(field.en, field.zh).to_string())?;
    }
    if settings.http_port.unwrap_or(8080) == settings.https_port.unwrap_or(8443) {
        return Err(locale
            .text(
                "HTTP and HTTPS need different ports.",
                "HTTP 和 HTTPS 端口必须不同。",
            )
            .into());
    }
    Ok(())
}

enum Control {
    Input(Entity<InputState>),
    Check(bool),
}

struct Row {
    field: Field,
    original: u64,
    control: Control,
}

impl Row {
    fn value(&self, cx: &App) -> Option<u64> {
        match &self.control {
            Control::Input(input) => input
                .read(cx)
                .value()
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|n| *n > 0 && *n <= self.field.limit.unwrap_or_default()),
            Control::Check(value) => Some(u64::from(*value)),
        }
    }

    fn change(&self, locale: Locale, cx: &App) -> Job<Option<Change>> {
        let after = self.value(cx).ok_or_else(|| {
            format!(
                "{} · {} 1–{}",
                locale.text(self.field.en, self.field.zh),
                locale.text("Enter an integer from", "请输入整数"),
                self.field.limit.unwrap_or_default()
            )
        })?;
        Ok((after != self.original).then_some(Change {
            field: self.field,
            before: self.original,
            after,
        }))
    }
}

pub(super) struct Form {
    host: Entity<InputState>,
    rows: Vec<Row>,
    pub(super) saving: bool,
    error: Option<String>,
}

impl Form {
    pub(super) fn new(settings: &DaoSettings, w: &mut Window, cx: &mut Cx) -> Self {
        let rows = CONNECTION
            .iter()
            .chain(STORAGE)
            .map(|&field| {
                let original = (field.read)(settings);
                let control = if field.limit.is_none() {
                    Control::Check(original != 0)
                } else {
                    let input =
                        cx.new(|cx| InputState::new(w, cx).default_value(original.to_string()));
                    cx.subscribe(&input, |s, _, event, cx| {
                        if matches!(event, InputEvent::Change) {
                            if let Some(form) = &mut s.pages.settings.form {
                                form.error = None
                            }
                            cx.notify();
                        }
                    })
                    .detach();
                    Control::Input(input)
                };
                Row {
                    field,
                    original,
                    control,
                }
            })
            .collect();
        Self {
            host: cx.new(|cx| InputState::new(w, cx).placeholder("api.example.com")),
            rows,
            saving: false,
            error: None,
        }
    }

    pub(super) fn sync(&mut self, settings: &DaoSettings, w: &mut Window, cx: &mut Cx) {
        // SettingsSaved is shared with Rules. Only acknowledge the values
        // actually published and keep every unrelated dirty editor intact.
        for row in &mut self.rows {
            let next = (row.field.read)(settings);
            if row.original == next {
                continue;
            }
            let value = row.value(cx);
            if value == Some(row.original) {
                match &mut row.control {
                    Control::Input(input) => {
                        input.update(cx, |i, cx| i.set_value(next.to_string(), w, cx))
                    }
                    Control::Check(checked) => *checked = next != 0,
                }
            } else if value != Some(next) {
                continue;
            }
            row.original = next;
        }
    }

    fn changes(&self, s: &Workspace, cx: &App) -> Job<Vec<Change>> {
        let changes = self
            .rows
            .iter()
            .filter_map(|r| r.change(s.locale(), cx).transpose())
            .collect::<Job<Vec<_>>>()?;
        Ok(changes)
    }

    fn save(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        let Some(form) = s.pages.settings.form.as_ref() else {
            return;
        };
        if form.saving {
            return;
        }
        let Ok(changes) = form.changes(s, cx) else {
            return;
        };
        if changes.is_empty() {
            return;
        }
        if let Some(form) = &mut s.pages.settings.form {
            form.saving = true;
            form.error = None;
        }
        let locale = s.locale();
        let draft = changes.clone();
        s.patch_settings_with(
            w,
            cx,
            move |settings| apply(settings, &changes, locale),
            move |s, error| {
                if let Some(form) = &mut s.pages.settings.form {
                    form.saving = false;
                    // Only reproduce field validation here. The notification owns write failures.
                    form.error =
                        error.and_then(|_| apply(&mut s.settings.clone(), &draft, locale).err());
                }
            },
        );
        cx.notify();
    }

    fn rows(
        &self,
        range: std::ops::Range<usize>,
        s: &Workspace,
        w: &Window,
        cx: &mut Cx,
    ) -> impl IntoElement {
        let stacked = w.viewport_size().width < w.rem_size() * 27.;
        let mut list = if stacked {
            v_form()
        } else {
            h_form().label_width((w.viewport_size().width * 0.36).min(w.rem_size() * 19.))
        };
        list = list.small().gap_y(crate::ui::unit(6.));
        for row in &self.rows[range] {
            let id = row.field.id;
            let label = s.t(row.field.en, row.field.zh);
            let busy = self.saving;
            match &row.control {
                Control::Input(input) => {
                    let row_invalid = row.value(cx).is_none();
                    list = list.child(
                        field()
                            .when(!stacked, |v| v.items_center())
                            .label_fn(move |_, cx| {
                                div()
                                    .when(row_invalid, |v| v.text_color(cx.theme().danger))
                                    .child(label)
                            })
                            .child(
                                crate::ui::field(input, 31., cx)
                                    .small()
                                    .aria_label(label)
                                    .id(id)
                                    .w_full()
                                    .max_w(crate::ui::unit(200.))
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .disabled(busy),
                            ),
                    );
                }
                Control::Check(checked) => {
                    list = list.child(
                        field().label_indent(false).child(
                            Checkbox::new(id)
                                .label(label)
                                .checked(*checked)
                                .disabled(busy)
                                .on_change(cx.listener(move |s, value: &bool, _, cx| {
                                    if let Some(form) = &mut s.pages.settings.form
                                        && let Some(row) =
                                            form.rows.iter_mut().find(|r| r.field.id == id)
                                    {
                                        row.control = Control::Check(*value);
                                        form.error = None;
                                        cx.notify();
                                    }
                                })),
                        ),
                    );
                }
            }
        }
        list
    }

    pub(super) fn connection(&self, s: &Workspace, w: &Window, cx: &mut Cx) -> Div {
        let mut rules = h_flex().gap_2().flex_wrap();
        for (route, id, label, count) in [
            (
                Route::Breakpoints,
                "open-breakpoints",
                s.t("Breakpoints", "断点"),
                s.settings.breakpoint_rules.len(),
            ),
            (
                Route::Rewrite,
                "open-rewrite",
                s.t("Rewrite rules", "重写规则"),
                s.settings.rewrite_rules.len()
                    + s.settings.map_rules.len()
                    + s.settings.dns_spoof_rules.len(),
            ),
        ] {
            rules = rules.child(
                h_flex()
                    .gap_1()
                    .child(
                        button(id, label)
                            .accessibility_label(format!("{label} · {count}"))
                            .on_click(cx.listener(move |s, _, w, cx| s.navigate(route, w, cx))),
                    )
                    .child(caption(count.to_string(), cx)),
            );
        }
        let hosts = &s.settings.ssl_proxying_hosts;
        let label = s.t("HTTPS inspection", "HTTPS 监听");
        let help = s.t("Inspect listed hosts only when SNI matches. Missing or mismatched SNI passes through. Saved hosts affect new connections only.",
            "仅解密名单内且 SNI 一致的主机，缺少 SNI 或名称冲突时直通。保存的主机设置仅影响新连接。");
        let apply_state = https_apply_state(
            s.running.is_some(),
            hosts,
            s.runtime_ssl_hosts.as_ref(),
            s.restart_required,
        );
        let apply_status = match apply_state {
            HttpsApplyState::ProxyStopped => s.t(
                "Saved hosts apply when the proxy starts.",
                "已保存的主机设置将在代理启动时应用。",
            ),
            HttpsApplyState::RuntimeUnknown => s.t(
                "The running HTTPS host list is unknown; whether saved hosts are active cannot be confirmed.",
                "当前运行中的 HTTPS 主机名单未知，无法确认已保存的主机是否生效。",
            ),
            HttpsApplyState::HostListsDiffer => s.t(
                "Saved and running HTTPS host lists differ. Restart the proxy to apply the saved list.",
                "已保存与运行中的 HTTPS 主机名单不同。重启代理后应用已保存名单。",
            ),
            HttpsApplyState::HostListMatches {
                other_restart_pending: true,
            } => s.t(
                "The saved HTTPS host list matches the running proxy. A restart is pending for other settings.",
                "已保存的 HTTPS 主机名单与运行中的代理一致。其他设置仍需重启。",
            ),
            HttpsApplyState::HostListMatches {
                other_restart_pending: false,
            } => s.t(
                "Host changes apply to new matching connections.",
                "主机更改仅应用于匹配的新连接。",
            ),
        };
        let apply_status_is_warning = matches!(
            apply_state,
            HttpsApplyState::RuntimeUnknown | HttpsApplyState::HostListsDiffer
        ) || matches!(
            apply_state,
            HttpsApplyState::HostListMatches {
                other_restart_pending: true
            }
        );
        let mut allowlist = v_flex().gap_2()
            .child(heading(format!("{label} · {}", hosts.len())))
            .child(hint(help,cx))
            .child(
                div()
                    .id("https-apply-status")
                    .role(Role::Status)
                    .text_xs()
                    .text_color(if apply_status_is_warning {
                        cx.theme().warning
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(apply_status),
            )
            .child(h_flex().gap_2()
                .child(div().flex_1().min_w_0().child(crate::ui::field(&self.host,31.,cx).id("https-host").aria_label(s.t("Exact host","精确主机名")).small()))
                .child(Button::new("add-https-host").small().ghost().label(s.t("Add host","添加主机"))
                    .disabled(s.ssl_busy || self.saving)
                    .on_click(cx.listener(|s,_,w,cx| {
                        let Some(form) = s.pages.settings.form.as_ref() else {return;};
                        let input = form.host.read(cx).value();
                        let Some(host) = commands::ssl_proxying::normalize_host(&input) else {
                            w.push_notification(s.t("Enter an exact ASCII host without a scheme, path or wildcard.","请输入精确的 ASCII 主机名，不含协议、路径或通配符。"),cx);
                            return;
                        };
                        if s.settings.ssl_proxying_hosts.contains(&host) {
                            w.push_notification(s.t("Host already listed.","该主机已在名单中。"),cx);
                            return;
                        }
                        s.change_ssl_host(host,false,w,cx);
                    }))));
        if hosts.is_empty() {
            allowlist = allowlist.child(hint(
                s.t(
                    "All new HTTPS tunnels pass through.",
                    "所有新 HTTPS 隧道均直通。",
                ),
                cx,
            ));
        }
        for host in hosts {
            let target = host.clone();
            allowlist = allowlist.child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(host.clone()),
                    )
                    .child(
                        Button::new(format!("remove-host-{host}"))
                            .small()
                            .ghost()
                            .label(s.t("Remove", "移除"))
                            .disabled(s.ssl_busy || self.saving)
                            .accessibility_label(format!("{} {host}", s.t("Remove", "移除")))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.change_ssl_host(target.clone(), true, w, cx)
                            })),
                    ),
            );
        }
        v_flex()
            .gap_4()
            .child(section(cx).child(allowlist))
            .child(
                section(cx)
                    .child(heading(
                        s.t("Save for next proxy start", "保存后下次启动代理时生效"),
                    ))
                    .child(self.rows(0..CONNECTION.len(), s, w, cx)),
            )
            .child(section(cx).child(rules))
    }

    pub(super) fn storage(&self, s: &Workspace, w: &Window, cx: &mut Cx) -> Div {
        let first = CONNECTION.len();
        let privacy = s.t(
            "Traffic may contain secrets. Disabling the cache clears evicted records.",
            "流量可能含敏感信息。关闭缓存会清除已移出内存的记录。",
        );
        v_flex()
            .gap_3()
            .child(heading(
                s.t("Save for next proxy start", "保存后下次启动代理时生效"),
            ))
            .child(self.rows(first..first + 2, s, w, cx))
            .child(self.rows(first + 4..self.rows.len(), s, w, cx))
            .child(hint(
                s.t("No database row limit.", "数据库不限记录条数。"),
                cx,
            ))
            .child(
                section(cx)
                    .child(heading(s.t("On save", "保存后立即生效")))
                    .child(self.rows(first + 2..first + 4, s, w, cx))
                    .child(hint(privacy, cx)),
            )
    }

    pub(super) fn footer(&self, s: &Workspace, cx: &mut Cx) -> Div {
        let changes = self.changes(s, cx);
        let busy = self.saving;
        let unchanged = matches!(&changes,Ok(v) if v.is_empty());
        let invalid = changes.as_ref().err().or(self.error.as_ref());
        let status = if busy {
            s.t("Saving…", "正在保存…")
        } else if invalid.is_some() {
            ""
        } else if !unchanged {
            s.t("Unsaved changes", "有未保存的更改")
        } else {
            ""
        };
        v_flex()
            .flex_shrink_0()
            .border_t_1()
            .border_color(cx.theme().border)
            .py_2()
            .px_3()
            .gap_1()
            .text_xs()
            .when_some(invalid, |v, e| {
                v.child(
                    div()
                        .id("settings-error")
                        .role(Role::Status)
                        .aria_label(e.clone())
                        .max_h_12()
                        .overflow_y_scroll()
                        .text_color(cx.theme().danger)
                        .child(e.clone()),
                )
            })
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .when(!status.is_empty(), |v| {
                        v.child(
                            div()
                                .id("settings-change-status")
                                .role(Role::Status)
                                .aria_label(status)
                                .font_weight(FontWeight::MEDIUM)
                                .child(status),
                        )
                    })
                    .when(s.restart_required && s.running.is_none(), |v| {
                        v.child(
                            div()
                                .text_color(cx.theme().warning)
                                .child(s.t("Restart proxy", "需重启代理")),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        button("settings-reload", s.t("Reload", "重新载入"))
                            .when(!unchanged, |b| {
                                b.tooltip(s.t(
                                    "Discard connection and storage edits",
                                    "放弃连接和存储的未保存修改",
                                ))
                            })
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, w, cx| {
                                // Do not let a delayed reload replace newer typing.
                                let Ok(snapshot) = s.backend.state.settings.try_lock() else {
                                    s.alert(
                                        s.t(
                                            "Settings are busy. Try again.",
                                            "设置正在更新，请稍后重试。",
                                        ),
                                        w,
                                        cx,
                                    );
                                    return;
                                };
                                s.settings = snapshot.clone();
                                drop(snapshot);
                                s.pages.settings.form = Some(Self::new(&s.settings, w, cx));
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("settings-save")
                            .primary()
                            .small()
                            .label(s.t("Save all", "全部保存"))
                            .disabled(busy || unchanged || changes.is_err())
                            .on_click(cx.listener(|s, _, w, cx| Self::save(s, w, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod apply_state_tests {
    use super::{HttpsApplyState, https_apply_state};
    use std::collections::HashSet;

    fn hosts(values: &[&str]) -> HashSet<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn unrelated_restart_does_not_mark_matching_https_hosts_pending() {
        let saved = vec!["active.example.test".to_owned()];
        let runtime = hosts(&["active.example.test"]);
        assert_eq!(
            https_apply_state(true, &saved, Some(&runtime), true),
            HttpsApplyState::HostListMatches {
                other_restart_pending: true
            }
        );
    }

    #[test]
    fn saved_and_runtime_host_sets_are_compared_without_order_dependence() {
        let saved = vec!["a.example.test".to_owned(), "b.example.test".to_owned()];
        let same = hosts(&["b.example.test", "a.example.test"]);
        assert_eq!(
            https_apply_state(true, &saved, Some(&same), false),
            HttpsApplyState::HostListMatches {
                other_restart_pending: false
            }
        );
        let different = hosts(&["a.example.test"]);
        assert_eq!(
            https_apply_state(true, &saved, Some(&different), false),
            HttpsApplyState::HostListsDiffer
        );
    }

    #[test]
    fn unknown_runtime_and_stopped_proxy_keep_distinct_states() {
        let saved = vec!["a.example.test".to_owned()];
        assert_eq!(
            https_apply_state(true, &saved, None, true),
            HttpsApplyState::RuntimeUnknown
        );
        assert_eq!(
            https_apply_state(false, &saved, None, false),
            HttpsApplyState::ProxyStopped
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{CONNECTION, Change, STORAGE, apply};
    use crate::Locale;
    use qianlier::settings::DaoSettings;

    #[test]
    fn every_editor_changes_only_its_persisted_field() {
        let initial = DaoSettings {
            http_port: None,
            https_port: None,
            ssl_proxying_hosts: vec!["unit.test".into()],
            upstream_servers: vec!["legacy.invalid".into()],
            ..Default::default()
        };
        for &field in CONNECTION.iter().chain(STORAGE) {
            let mut edited = initial.clone();
            let before = (field.read)(&initial);
            let after = if field.limit.is_some() {
                before + 1
            } else {
                1 - before
            };
            apply(
                &mut edited,
                &[Change {
                    field,
                    before,
                    after,
                }],
                Locale::En,
            )
            .unwrap();
            let mut expected = serde_json::to_value(&initial).unwrap();
            expected[field.id] = if field.limit.is_some() {
                after.into()
            } else {
                (after != 0).into()
            };
            assert_eq!(
                serde_json::to_value(&edited).unwrap(),
                expected,
                "{}",
                field.id
            );
        }
    }

    #[test]
    fn conflicting_port_edit_requires_reload() {
        let mut settings = DaoSettings {
            http_port: Some(8888),
            ..Default::default()
        };
        let change = Change {
            field: CONNECTION[0],
            before: 8080,
            after: 9080,
        };
        assert!(
            apply(&mut settings, &[change], Locale::En)
                .unwrap_err()
                .contains("Reload")
        );
        assert_eq!(settings.http_port, Some(8888));
    }
}
