//! Window-local clear incidents. No raw errors, traffic or paths in this model.
use super::*;
use qianlier::model::traffic::{
    ClearFailureKind::{self, *},
    ClearResult, ClearScope, RecoveryCopy, RecoveryTicket,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ClearNotice {
    scope: ClearScope,
    generation: u64,
    failure: Option<ClearFailureKind>,
    copy: RecoveryCopy,
    ticket: Option<RecoveryTicket>,
    pub(super) muted: bool,
    time: Option<u64>,
}

// Only the store holds file identities and locations. Keep one receipt for
// display, with a compact link for each earlier copy in the same stage.
#[derive(Clone, Copy, PartialEq, Eq)]
struct CopyLink {
    ticket: RecoveryTicket,
    generation: u64,
}

#[derive(Default)]
pub(super) struct ClearHistory {
    earlier: Vec<CopyLink>,
    index: usize,
    // A different dataset can never settle an ordinary failed clear.
    pending: Vec<ClearNotice>,
}

impl ClearHistory {
    pub(super) fn merge(&mut self, previous: ClearNotice, next: ClearNotice) {
        if let Some(link) = previous.link() {
            if next.ticket != previous.ticket {
                self.earlier.push(link);
            }
            self.index = self.earlier.len();
        } else if !previous.manual() && !previous.scope.same_dataset(next.scope) {
            self.pending.retain(|n| !n.scope.same_dataset(next.scope));
            self.pending.push(previous);
        }
    }

    fn selected(&self, latest: ClearNotice) -> Option<CopyLink> {
        if self.index == self.earlier.len() {
            latest.link()
        } else {
            self.earlier.get(self.index).copied()
        }
    }

    fn settle(&mut self, latest: &mut ClearNotice, scope: ClearScope) -> bool {
        if latest.manual() {
            return false;
        }
        self.pending.retain(|n| !n.scope.same_dataset(scope));
        if !latest.scope.same_dataset(scope) {
            return false;
        }
        if let Some(previous) = self.pending.pop() {
            *latest = previous;
            return false;
        }
        true
    }
}

impl ClearNotice {
    fn new(scope: ClearScope, result: &ClearResult) -> Option<Self> {
        let (generation, failure, copy, ticket) = match result {
            Ok(commit) if commit.recovery_copy() == RecoveryCopy::None => return None,
            Ok(commit) => (
                commit.generation(),
                None,
                commit.recovery_copy(),
                commit.recovery_ticket(),
            ),
            Err(error) => (
                error.generation(),
                Some(error.kind()),
                error.recovery_copy(),
                error.recovery_ticket(),
            ),
        };
        Some(Self {
            scope,
            generation,
            failure,
            copy,
            // A rejected scope gives no right to locate the current store's copy.
            ticket: ticket.filter(|_| failure != Some(ScopeChanged)),
            muted: false,
            time: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|t| t.as_secs()),
        })
    }

    fn manual(self) -> bool {
        self.failure.is_none()
            || matches!(self.failure, Some(SpillRestoreFailed))
            || (self.failure != Some(ScopeChanged) && self.copy != RecoveryCopy::None)
    }

    pub(super) fn groups_with(self, other: Self) -> bool {
        self.failure == other.failure && self.ticket.is_some() == other.ticket.is_some()
    }

    fn link(self) -> Option<CopyLink> {
        self.ticket.map(|ticket| CopyLink {
            ticket,
            generation: self.scope.generation(),
        })
    }

    fn retryable(self) -> bool {
        !self.manual()
            && !self.scope.recovery_pending()
            && matches!(
                self.failure,
                Some(
                    PrepareRecovery
                        | ReplaceSnapshot
                        | SpillWithoutSnapshot
                        | SpillSnapshotRestored
                )
            )
    }

    fn title(self) -> (&'static str, &'static str) {
        match self.failure {
            None => (
                "Cleared · private copy needs attention",
                "清空已提交，私密副本待处理",
            ),
            Some(ScopeChanged) => ("Sessions changed · clear cancelled", "范围已变，未执行清空"),
            Some(PrepareRecovery) => ("Clear stopped · backup failed", "准备恢复副本失败，未清空"),
            Some(RefreshRecovery) => (
                "Clear stopped · new backup failed",
                "准备新副本失败，未清空",
            ),
            Some(ReplaceSnapshot) => (
                "Snapshot write failed · sessions kept",
                "快照写入失败，未清空",
            ),
            Some(SpillWithoutSnapshot) => ("Body cache clear failed", "临时正文库清空失败"),
            Some(SpillSnapshotRestored) => (
                "Cache clear failed · snapshot rewritten",
                "临时库清空失败，已回写快照",
            ),
            Some(SpillRestoreFailed) => (
                "Clear and rollback failed · secure copy now",
                "清空与回滚均失败，请立即保全副本",
            ),
        }
    }

    fn diagnostic(self) -> String {
        let (category, stage, code) = match self.failure {
            None => ("committed", "copy_cleanup", "CL08"),
            Some(ScopeChanged) => ("rejected", "scope", "CL01"),
            Some(PrepareRecovery) => ("uncommitted", "prepare_copy", "CL02"),
            Some(RefreshRecovery) => ("uncommitted", "refresh_copy", "CL03"),
            Some(ReplaceSnapshot) => ("uncommitted", "replace_snapshot", "CL04"),
            Some(SpillWithoutSnapshot) => ("uncommitted", "spill", "CL05"),
            Some(SpillSnapshotRestored) => ("uncommitted", "spill_snapshot_rewritten", "CL06"),
            Some(SpillRestoreFailed) => ("manual_recovery", "spill_restore_failed", "CL07"),
        };
        let copy_code = match self.copy {
            RecoveryCopy::None => "none",
            RecoveryCopy::Retained => "retained",
            RecoveryCopy::CleanupFailed(std::io::ErrorKind::PermissionDenied) => {
                "permission_denied"
            }
            RecoveryCopy::CleanupFailed(_) => "cleanup_failed",
        };
        let time = self
            .time
            .map_or_else(|| "unknown".to_owned(), |time| time.to_string());
        format!(
            "category={category} stage={stage} unix_s={time} generation={} code={code} copy_code={copy_code}",
            self.generation
        )
    }

    fn help(self, locale: Locale) -> String {
        let t = |en: &'static str, zh: &'static str| locale.text(en, zh);
        let mut parts = Vec::new();
        match self.failure {
            None => {
                parts.push(t("The active list and cold index were cleared. Selection and drafts were released.", "活动列表和冷索引已清空，选择与草稿已释放。"));
                parts.push(if self.scope.snapshot_enabled() {
                    t("An empty snapshot was written.", "已写入空快照。")
                } else {
                    t(
                        "Snapshot writing was off. Existing disk data was not checked.",
                        "快照写入已关闭，未核查磁盘旧数据。",
                    )
                });
                parts.push(if self.scope.spill_enabled() {
                    t(
                        "Temporary body deletion committed.",
                        "临时库正文删除已提交。",
                    )
                } else {
                    t(
                        "The body cache was off. Older disk copies may remain.",
                        "临时正文库未启用，旧落盘内容可能仍在。",
                    )
                });
            }
            Some(ScopeChanged) => {
                parts.push(t("This attempt changed no records, cold index, bodies, snapshot, copy, selection or drafts. Review the current list and start a new confirmation.", "本次未改动记录、冷索引、正文、快照、副本、选择或草稿。请核对当前列表后重新发起确认。"));
            }
            Some(kind) => {
                parts.push(t(
                    "This clear kept the active list, cold index, selection and drafts.",
                    "本次清空保留活动列表、冷索引、选择和草稿。",
                ));
                parts.push(match kind {
                    PrepareRecovery | RefreshRecovery | ReplaceSnapshot => t("The main snapshot was not replaced. Temporary bodies were untouched. No rollback was needed.", "主快照未替换，临时库正文未动，无须回滚。"),
                    SpillWithoutSnapshot => t("Body deletion did not commit. Snapshot writing was off. No rollback was needed.", "临时正文删除未提交，未启用快照写入，无须回滚。"),
                    SpillSnapshotRestored => t("Body deletion did not commit. The session snapshot was written back. Clearing still failed.", "临时正文删除未提交，会话快照已回写，本次清空仍失败。"),
                    SpillRestoreFailed => t("Body deletion did not commit. Snapshot rollback failed. The main snapshot may be empty. Manual recovery is required.", "临时正文删除未提交，快照回滚失败，主快照可能为空。需要人工恢复。"),
                    ScopeChanged => t("Review the current scope.", "请核对当前范围。"),
                });
            }
        }
        if self.failure != Some(ScopeChanged) {
            parts.push(match self.copy {
                RecoveryCopy::None if self.scope.recovery_pending() => t("This attempt tracked no new copy. Find earlier copies in their original notices and secure them before quitting.", "本次未登记新副本。请从原通知分别查找之前的副本，退出前先安全保全。"),
                RecoveryCopy::None => t("No recovery copy is tracked for this attempt. Check disk space and write access before confirming again.", "本次未登记恢复副本。请先检查磁盘空间和写入权限，再重新确认。"),
                RecoveryCopy::Retained => t("A private copy was retained. Its current availability must be checked.", "已保留私密副本，当前位置仍需核实。"),
                RecoveryCopy::CleanupFailed(_) => t("Removing a private copy failed. It may contain sensitive bodies.", "私密副本清理失败，可能仍含敏感正文。"),
            });
            if self.ticket.is_some() {
                parts.push(t("This file belongs to the original dataset. Later clears leave it alone. It covers eligible hot sessions only. Never restore intentionally cleared data.", "此文件归属原数据集，后续清空不处理该文件。只包含符合快照条件的热会话，请勿还原主动清除的数据。"));
                #[cfg(not(unix))]
                parts.push(t("This platform cannot verify or display the location. Ask an administrator before quitting.", "此平台不支持核验和显示位置，退出前请联系管理员。"));
            }
            if self.ticket.is_some() && !cfg!(unix) {
                parts.push(t(
                    "Do not repeat the clear or restore intentionally cleared data.",
                    "请勿重复清空或还原主动清除的数据。",
                ));
            } else if self.failure.is_none() {
                parts.push(t("Do not repeat the clear or restore deleted data. Locate the residual copy and arrange secure cleanup with an administrator.", "请勿重复清空或还原已清除的数据。请定位残余副本，联系管理员安全处理。"));
            } else if self.manual() {
                parts.push(t("Before quitting, locate and secure the private copy separately. Keep the original intact. Have an administrator verify both snapshots before any repair. Do not retry clearing.", "退出前请先定位私密副本，另行安全保全，保持原件不变。请管理员核实主快照和副本后再处理，勿重复清空。"));
            }
        }
        parts.push(t("Restart does not restore copies. Historical SQL records and external exports are untouched. Physical erasure is not guaranteed.", "重启不会自动恢复副本。历史数据库和外部导出未删除，不保证物理擦除。"));
        parts.join(" ")
    }
}

impl Workspace {
    pub(crate) fn record_clear_result(
        &mut self,
        scope: ClearScope,
        result: &ClearResult,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.notifications.copied_clear = None;
        if result.is_ok() {
            for entry in &mut self.notifications.entries {
                if !entry.recovered
                    && let Some(latest) = entry.issue.clear.as_mut()
                    && entry.clear_history.settle(latest, scope)
                {
                    entry.recovered = true;
                    entry.unread = false;
                    if entry.fold_card(&self.menu_focus.notifications, w, cx) {
                        w.remove_notification1::<ErrorCard>(entry.id, cx);
                    }
                }
            }
        }
        if let Some(clear) = ClearNotice::new(scope, result) {
            let (en, zh) = clear.title();
            let mut issue = Issue::localized(Fault::Clear, en, zh);
            issue.clear = Some(clear);
            self.publish(issue, w, cx);
        }
    }

    // Folding a toast for a narrow window or a focused input must never hide
    // the last route-independent path to an unresolved incident.
    pub(crate) fn clear_reminder(&self, cx: &Cx) -> Option<Div> {
        let state = &self.notifications;
        let entry = state
            .entries
            .iter()
            .rev()
            .find(|e| !e.recovered && e.issue.clear.is_some_and(|notice| !notice.muted))?;
        if entry.fold.is_some() {
            return None;
        }
        let id = entry.id;
        Some(
            h_flex()
                .flex_shrink_0()
                .gap_2()
                .px_3()
                .py_1()
                .bg(ui::palette(cx).danger_surface)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .child(entry.issue.title(self.chinese, entry.count)),
                )
                .child(
                    Button::new("clear-notice-details")
                        .small()
                        .outline()
                        .label(self.t("Details and help", "详情与帮助"))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if let Some(index) = s
                                .notifications
                                .entries
                                .iter()
                                .rev()
                                .position(|e| e.id == id && !e.recovered)
                            {
                                s.show_notifications(true, w, cx);
                                if s.notifications.open {
                                    w.focus(&s.menu_focus.notifications, cx);
                                    s.notifications.history_scroll.scroll_to_top_of_item(index);
                                }
                            }
                        })),
                ),
        )
    }

    fn current_clear_notice(&self, id: usize, clear: ClearNotice) -> bool {
        self.notifications
            .entries
            .iter()
            .any(|e| e.id == id && !e.recovered && e.issue.clear == Some(clear))
    }

    fn select_clear_copy(
        &mut self,
        id: usize,
        clear: ClearNotice,
        from: usize,
        to: usize,
        cx: &mut Cx,
    ) {
        if self.notifications.open
            && let Some(entry) = self
                .notifications
                .entries
                .iter_mut()
                .find(|e| e.id == id && !e.recovered && e.issue.clear == Some(clear))
            && entry.clear_history.index == from
            && to <= entry.clear_history.earlier.len()
        {
            entry.clear_history.index = to;
            cx.notify();
        }
    }

    fn locate_clear_copy(
        &mut self,
        id: usize,
        clear: ClearNotice,
        selected: CopyLink,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if !self.notifications.open
            || !self.notifications.entries.iter().any(|e| {
                e.id == id
                    && !e.recovered
                    && e.issue.clear == Some(clear)
                    && e.clear_history.selected(clear) == Some(selected)
            })
        {
            return;
        }
        // Only this explicit, local prompt receives the verified location.
        // Never invoke a shell, open a file or transfer its contents.
        let location = self
            .backend
            .state
            .traffic_store
            .try_lock()
            .ok()
            .and_then(|store| {
                let path = store.recovery_location(selected.ticket)?.to_str()?;
                (!path.chars().any(char::is_control)).then(|| path.to_owned())
            });
        let detail = match location {
            Some(path) => {
                let guide = if clear.failure.is_none() {
                    self.t("Residual copy only. Do not restore. Arrange secure cleanup.", "仅为残余副本，请勿恢复。请安排安全清理。")
                } else {
                    self.t("Before quitting, secure this original copy separately. Restart will not restore it. Never restore intentionally cleared data.", "退出前请另行安全保全这份原始副本，重启不会自动恢复。请勿还原主动清除的数据。")
                };
                format!("{guide}\n\n{path}")
            }
            None if !cfg!(unix) => self.t("Location verification is unsupported on this platform. Ask an administrator before quitting.", "此平台不支持位置核验，退出前请联系管理员。").to_owned(),
            None => self.t("The copy is busy, expired or cannot be verified. Do not use another file. Check again before quitting or contact an administrator.", "副本正忙、已失效或无法核实。请勿使用其他文件，退出前请再次核实或联系管理员。").to_owned(),
        };
        self.show_notifications(false, w, cx);
        w.focus(&self.menu_focus.notifications, cx);
        let answer = w.prompt(
            PromptLevel::Info,
            self.t("Private copy location", "私密副本位置"),
            Some(&detail),
            &[self.t("Close", "关闭")],
            cx,
        );
        cx.spawn(async move |_, _| {
            if answer.await.is_err() {
                eprintln!("Private location prompt dismissed");
            }
        })
        .detach();
    }

    pub(super) fn clear_details(&self, entry: &Entry, clear: ClearNotice, cx: &Cx) -> Div {
        let id = entry.id;
        let retry = !entry.recovered && clear.retryable();
        let applicable = retry && self.can_retry_clear(clear.scope);
        let copied = self.notifications.copied_clear == Some(id);
        let selected = entry
            .clear_history
            .selected(clear)
            .filter(|_| !entry.recovered);
        let index = entry.clear_history.index;
        let total = entry.clear_history.earlier.len() + 1;
        v_flex()
            .gap_2()
            .when_some(selected.filter(|_| total > 1), |v, link| {
                let label = format!(
                    "{} {}/{} · {} {}",
                    self.t("Copy", "副本"),
                    index + 1,
                    total,
                    self.t("Original generation", "原数据代次"),
                    link.generation
                );
                let position = div()
                    .id(("clear-copy-position", id))
                    .role(Role::Status)
                    .aria_label(label.clone());
                #[cfg(test)]
                let label = {
                    // Observe the same text leaf that paints inside this copy's position.
                    let text = SharedString::from(label);
                    gpui_kit::base::TestTextExt::test_text(text.clone(), text)
                };
                v.child(
                    h_flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            Button::new(("clear-older", id))
                                .small()
                                .outline()
                                .label(self.t("Previous copy", "上一份"))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.select_clear_copy(
                                        id,
                                        clear,
                                        index,
                                        (index + total - 1) % total,
                                        cx,
                                    )
                                })),
                        )
                        .child(
                            Button::new(("clear-newer", id))
                                .small()
                                .outline()
                                .label(self.t("Next copy", "下一份"))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.select_clear_copy(id, clear, index, (index + 1) % total, cx)
                                })),
                        )
                        .child(position.child(label)),
                )
            })
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .child(
                        Button::new(("clear-copy-diagnostic", id))
                            .small()
                            .outline()
                            .label(if copied {
                                self.t("Copied", "已复制")
                            } else if total > 1 {
                                self.t("Copy latest diagnostics", "复制最近一次脱敏诊断")
                            } else {
                                self.t("Copy diagnostics", "复制脱敏诊断")
                            })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if s.notifications.open
                                    && s.notifications
                                        .entries
                                        .iter()
                                        .any(|e| e.id == id && e.issue.clear == Some(clear))
                                {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        clear.diagnostic(),
                                    ));
                                    s.notifications.copied_clear = Some(id);
                                    cx.notify();
                                }
                            })),
                    )
                    .when_some(selected, |v, link| {
                        v.child(
                            Button::new(("clear-locate", id))
                                .small()
                                .outline()
                                .label(self.t("Locate copy…", "定位副本…"))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.locate_clear_copy(id, clear, link, w, cx)
                                })),
                        )
                    })
                    .when(applicable, |v| {
                        v.child(
                            Button::new(("clear-retry", id))
                                .small()
                                .outline()
                                .label(self.t("Review and retry…", "核对并重试…"))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    if s.notifications.open
                                        && s.current_clear_notice(id, clear)
                                        && clear.retryable()
                                    {
                                        s.show_notifications(false, w, cx);
                                        w.focus(&s.menu_focus.notifications, cx);
                                        s.begin_clear(Some(clear.scope), w, cx);
                                    }
                                })),
                        )
                    })
                    .when(!entry.recovered, |v| {
                        v.child(
                            Button::new(("clear-dismiss", id))
                                .small()
                                .ghost()
                                .label(if total > 1 && clear.muted {
                                    self.t("Resume group reminder", "恢复本组提醒")
                                } else if total > 1 {
                                    self.t("Mute group reminder", "静音本组提醒")
                                } else if clear.muted {
                                    self.t("Resume reminder", "恢复提醒")
                                } else {
                                    self.t("Mute reminder", "静音提醒")
                                })
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    if s.notifications.open && s.current_clear_notice(id, clear) {
                                        w.focus(&s.menu_focus.notifications, cx);
                                        if let Some(entry) = s
                                            .notifications
                                            .entries
                                            .iter_mut()
                                            .find(|entry| entry.id == id)
                                        {
                                            entry.unread = false;
                                            entry.issue.clear = Some(ClearNotice {
                                                muted: !clear.muted,
                                                ..clear
                                            });
                                            if entry.fold_card(&s.menu_focus.notifications, w, cx) {
                                                w.remove_notification1::<ErrorCard>(entry.id, cx);
                                            }
                                        }
                                        cx.notify();
                                    }
                                })),
                        )
                    }),
            )
            .when(retry && !applicable, |v| {
                v.child(self.t(
                    "Retry unavailable. Review current sessions before starting a new clear.",
                    "暂不可重试。请先核对当前会话，再重新发起清空。",
                ))
            })
            .when(!entry.clear_history.pending.is_empty(), |v| {
                v.child(self.t(
                    "Other datasets also have unresolved attempts.",
                    "其他数据集也有未解决的清空记录。",
                ))
            })
            .child(div().text_color(cx.theme().muted_foreground).child(format!(
                "{} · {}",
                self.t(
                    "Latest attempt · original generation",
                    "最近一次 · 原数据代次"
                ),
                clear.scope.generation()
            )))
            .child(div().child(clear.help(self.locale())))
    }
}

#[cfg(test)]
impl Notifications {
    #[cfg(unix)]
    pub(crate) fn clear_copy_for_test(&self, id: usize) -> (usize, usize, u64, RecoveryTicket) {
        let entry = self.entries.iter().find(|e| e.id == id).unwrap();
        let history = &entry.clear_history;
        let clear = entry.issue.clear.unwrap();
        let link = history.selected(clear).unwrap();
        assert!(!entry.recovered && !clear.retryable());
        assert_eq!(entry.count, history.earlier.len() + 1);
        (history.index, entry.count, link.generation, link.ticket)
    }

    pub(crate) fn clear_entry_for_test(&self) -> Option<(usize, bool)> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.issue.clear.is_some())
            .map(|e| (e.id, e.recovered))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ClearHistory, ClearNotice, Locale, RecoveryCopy, RefreshRecovery, ReplaceSnapshot,
        ScopeChanged, SpillRestoreFailed, SpillSnapshotRestored, SpillWithoutSnapshot,
    };

    #[test]
    fn grouped_clear_failures_settle_only_the_matching_dataset() {
        let dir = tempfile::tempdir().unwrap();
        let first = qianlier::model::traffic::TrafficStore::new_in(dir.path(), false, false);
        let other = qianlier::model::traffic::TrafficStore::new_in(dir.path(), false, false);
        let old = ClearNotice {
            scope: first.clear_scope(),
            generation: 0,
            failure: Some(SpillWithoutSnapshot),
            copy: RecoveryCopy::None,
            ticket: None,
            muted: false,
            time: None,
        };
        let mut latest = ClearNotice {
            scope: other.clear_scope(),
            ..old
        };
        assert!(old.groups_with(latest));
        let mut history = ClearHistory::default();
        history.merge(old, latest);
        assert!(!history.settle(&mut latest, other.clear_scope()));
        assert!(latest == old);
        assert!(!history.settle(&mut latest, other.clear_scope()));
        assert!(history.settle(&mut latest, first.clear_scope()));
    }

    #[test]
    fn clear_diagnostic_is_allowlisted_and_manual_copy_never_retries() {
        let dir = tempfile::tempdir().unwrap();
        let store = qianlier::model::traffic::TrafficStore::new_in(dir.path(), false, false);
        let mut notice = ClearNotice {
            scope: store.clear_scope(),
            generation: 7,
            failure: Some(SpillRestoreFailed),
            copy: RecoveryCopy::Retained,
            ticket: None,
            muted: false,
            time: Some(123),
        };
        assert_eq!(
            notice.diagnostic(),
            "category=manual_recovery stage=spill_restore_failed unix_s=123 generation=7 code=CL07 copy_code=retained"
        );
        assert!(notice.help(Locale::En).contains("may be empty"));
        assert!(notice.help(Locale::ZhCn).contains("退出前"));
        for failure in [
            None,
            Some(ScopeChanged),
            Some(SpillRestoreFailed),
            Some(ReplaceSnapshot),
            Some(RefreshRecovery),
        ] {
            notice.failure = failure;
            assert!(!notice.retryable());
        }
        notice.failure = None;
        assert!(notice.help(Locale::En).contains("Do not repeat"));
        assert!(!notice.help(Locale::ZhCn).contains("人工恢复"));
        notice.failure = Some(SpillSnapshotRestored);
        notice.copy = RecoveryCopy::None;
        assert!(notice.retryable());
        assert!(notice.help(Locale::En).contains("Clearing still failed"));
    }
}
