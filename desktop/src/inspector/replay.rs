#[cfg(test)]
mod tests;

use super::*;

impl Workspace {
    pub(super) fn copy_curl(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(record) = self.ins.record.as_ref().and_then(|r| r.as_proxy()) else {
            return;
        };
        let Ok(command) = body::curl(record) else {
            let request = &record.request;
            let reason = if request.body_omitted() {
                if request.body.is_none() {
                    self.t(
                        "Cannot confirm the full request body. Nothing copied.",
                        "无法确认请求正文是否完整，未复制。",
                    )
                } else {
                    self.t(
                        "Request body was not saved. Nothing copied.",
                        "请求正文未保存，未复制。",
                    )
                }
            } else if request.body.as_ref().is_some_and(|b| b.truncated) {
                self.t(
                    "Request body was truncated. Nothing copied.",
                    "请求正文已截断，未复制。",
                )
            } else {
                self.t(
                    "Invalid HTTP request. Nothing copied.",
                    "HTTP 请求无效，未复制。",
                )
            };
            self.alert(reason, w, cx);
            return;
        };
        let epoch = self.ins.selection_epoch;
        let warning = self.t(
            "The URL, headers and captured text body may contain secrets. Known credential fields and binary bodies are omitted.",
            "网址、请求头和已捕获的文本正文可能含有敏感信息。将省略已知凭据字段和二进制正文。",
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            self.t("Copy request as cURL?", "将请求复制为 cURL？"),
            Some(warning),
            &[self.t("Cancel", "取消"), self.t("Copy", "复制")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if answer.await == Ok(1)
                && let Err(error) = this.update_in(cx, |s, w, cx| {
                    if s.ins.selection_epoch != epoch || s.replaying() {
                        return;
                    }
                    cx.write_to_clipboard(ClipboardItem::new_string(command));
                    s.proxy_feedback(s.t("Copied cURL", "已复制 cURL"), w, cx);
                })
            {
                eprintln!("Clipboard window closed: {error}");
            }
        })
        .detach();
    }
}

mod confirm;
mod editor;
mod thread;
pub(super) use editor::Editor;
pub(super) use thread::{Difference, Threads};

use commands::proxy::ReplayFailure;
use editor::{Action, Phase};

#[derive(Clone, Copy, PartialEq, Eq)]
struct FailureNotice {
    title: [&'static str; 2],
    guidance: [&'static str; 2],
}

fn failure_notice(reason: ReplayFailure, edited: bool) -> FailureNotice {
    use ReplayFailure::*;
    let uncertain = matches!(reason, NoResponse | IncompleteResponse | Interrupted);
    let title = match (edited, uncertain) {
        (true, true) => ["Edited replay outcome unknown", "修改稿重放结果待核对"],
        (false, true) => ["Original replay outcome unknown", "原件重放结果待核对"],
        (true, false) => ["Edited replay failed", "修改稿重放失败"],
        (false, false) => ["Original replay failed", "原件重放失败"],
    };
    let zh = match reason {
        SourceUnavailable => "原会话不可用，未发送请求。",
        InvalidRequest => "未发送请求。请检查方法、地址、请求头和正文大小。",
        ClientSetup => "无法初始化重放客户端，未发送请求。",
        Connection => "未能连接到服务器。请检查地址和网络连接。",
        NoResponse => "未收到响应。服务器可能已处理请求，请核对后再重试。",
        IncompleteResponse => "响应未接收完整。请核对处理结果后再重试。",
        SourceChanged => "已收到响应，但原会话已过期。请核对处理结果后再重试。",
        Interrupted => "重放中断，处理结果未知。请核对后再重试。",
    };
    FailureNotice {
        title,
        guidance: [reason.message(), zh],
    }
}

impl Workspace {
    pub fn replaying(&self) -> bool {
        self.ins.replay.is_some()
    }

    pub(crate) fn active_replay(&self) -> Option<AnyElement> {
        self.ins
            .replay
            .as_ref()
            .map(|v| v.clone().into_any_element())
    }

    pub(crate) fn sync_replay_locale(&self, cx: &mut Cx) {
        if let Some(editor) = &self.ins.replay {
            editor.update(cx, |e, cx| e.localize(self.locale(), cx));
        }
    }

    pub(crate) fn replay_selected(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.in_network_tool() || self.ins.sending || self.replaying() || w.has_active_dialog(cx)
        {
            return;
        }
        let Some(record) = self
            .ins
            .record
            .as_ref()
            .and_then(|r| r.as_proxy())
            .filter(|r| r.id == self.ins.selected)
        else {
            self.alert(
                self.t("Select a proxy session first.", "请先选择代理会话。"),
                w,
                cx,
            );
            return;
        };
        let Some(source) = self.ins.record.clone() else {
            return;
        };
        self.ins.replay_return = w.focused(cx);
        let editor = if let Some(saved) = self.ins.drafts.remove(&record.id) {
            saved
        } else {
            let editor = cx.new(|cx| Editor::new(record, w, cx));
            cx.subscribe_in(&editor, w, |s, editor, event: &Action, w, cx| {
                if s.ins.replay.as_ref() != Some(editor) {
                    return;
                }
                match *event {
                    Action::Back => s.leave_replay(w, cx),
                    Action::Reset => {
                        if !s.ins.sending {
                            s.ins.replay = None;
                            let target = s.ins.replay_return.take();
                            s.replay_selected(w, cx);
                            s.ins.replay_return = target;
                        }
                    }
                    Action::Send(edited) => s.submit_replay(Some(edited), w, cx),
                    Action::Retry => s.submit_replay(None, w, cx),
                    Action::Cancel => s.cancel_replay(w, cx),
                    Action::History(id) => s.load_replay(id, w, cx),
                }
            })
            .detach();
            editor
        };
        editor.update(cx, |e, cx| {
            e.activate(
                source,
                self.locale(),
                self.settings.max_body_capture_size,
                &self.ins.threads,
                w,
                cx,
            )
        });
        // Even returning to this exact detail cannot revive a history click
        // that predated the editor. Never let begin_detail bypass leave_replay.
        self.ins.history_sequence = self.ins.history_sequence.wrapping_add(1);
        self.ins.replay = Some(editor);
        cx.notify();
    }

    fn leave_replay(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.ins.sending {
            return;
        }
        if let Some(editor) = self.ins.replay.take() {
            editor.update(cx, |e, cx| e.deactivate(cx));
            self.ins.drafts.insert(self.ins.selected.clone(), editor);
            self.ins.replay_sequence = self.ins.replay_sequence.wrapping_add(1);
            let deferred = std::mem::take(&mut self.ins.deferred_304_format);
            if self.ins.tab == 2
                && (deferred || (self.ins.navigation.loading && self.ins.current_304.is_some()))
            {
                // Coalesce hidden refreshes and an interrupted initial lookup.
                self.format(w, cx);
            }
        }
        let focus = self
            .ins
            .replay_return
            .take()
            .unwrap_or_else(|| self.list_focus.clone());
        w.defer(cx, move |w, cx| w.focus(&focus, cx));
        cx.notify();
    }

    pub(crate) fn replay_escape(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.notifications.open {
            self.show_notifications(false, w, cx);
        } else if !w.notifications(cx).is_empty() {
            self.fold_notifications(w, cx);
            if !w.has_focused_input(cx) && !self.menu_focus.notifications.is_focused(w) {
                self.restore_retry(w, cx);
            }
        } else if self.ins.sending {
            self.cancel_replay(w, cx);
        } else {
            self.leave_replay(w, cx);
        }
    }

    fn restore_retry(&self, w: &mut Window, cx: &mut Cx) {
        if let Some(editor) = &self.ins.replay {
            editor.update(cx, |e, cx| e.focus_retry(w, cx));
        }
    }

    pub(crate) fn replay_shortcut(&mut self, w: &mut Window, cx: &mut Cx) {
        if self
            .ins
            .replay
            .as_ref()
            .is_some_and(|e| e.update(cx, |e, cx| e.editing(w, cx)))
        {
            self.submit_replay(Some(true), w, cx);
        }
    }

    fn cancel_replay(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(editor) = &self.ins.replay {
            if editor.read(cx).phase != Phase::Sending {
                return;
            }
            self.ins.replay_cancel = None;
            self.ins.sending = false;
            self.ins.replay_sequence = self.ins.replay_sequence.wrapping_add(1);
            editor.update(cx, |e, cx| e.cancel(true, w, cx));
            cx.notify();
        }
    }

    fn load_replay(&mut self, index: usize, w: &mut Window, cx: &mut Cx) {
        let Some(editor) = self.ins.replay.clone() else {
            return;
        };
        if self.ins.sending {
            return;
        }
        let Some(id) = editor.read(cx).history.get(index).cloned() else {
            return;
        };
        let b = self.backend.clone();
        self.ins.replay_sequence = self.ins.replay_sequence.wrapping_add(1);
        let seq = self.ins.replay_sequence;
        self.run(
            w,
            cx,
            async move { Ok(load_record(&b, &id).await) },
            move |s, result, w, cx| {
                if s.ins.replay_sequence == seq && s.ins.replay.as_ref() == Some(&editor) {
                    editor.update(cx, |e, cx| {
                        // A refresh can evict this child while the read is in flight.
                        let current = result.filter(|record| {
                            record.as_proxy().is_some_and(|r| e.history.contains(&r.id))
                        });
                        e.show_result(current, w, cx);
                    });
                }
            },
        );
    }

    fn submit_replay(&mut self, edited: Option<bool>, w: &mut Window, cx: &mut Cx) {
        if self.ins.sending {
            return;
        }
        let Some(editor) = self.ins.replay.clone() else {
            return;
        };
        let Some(record) = self
            .ins
            .record
            .as_ref()
            .and_then(|r| r.as_proxy())
            .filter(|r| r.id == self.ins.selected)
        else {
            return;
        };
        let next = self.ins.replay_sequence.wrapping_add(1);
        let retry = edited.is_none();
        let Some(attempt) = editor.update(cx, |e, cx| match edited {
            Some(edited) => e
                .prepare(record, edited, self.settings.max_body_capture_size, w, cx)
                .map(|(input, identity)| editor::Attempt {
                    chain: next,
                    input,
                    identity,
                    edited,
                }),
            None => e.retry(cx),
        }) else {
            return;
        };
        let editor::Attempt {
            chain,
            input,
            identity,
            edited,
        } = attempt.clone();
        let dataset = self.ins.dataset;
        self.ins.replay_sequence = next;
        let seq = self.ins.replay_sequence;
        self.ins.sending = true;
        let (cancel, cancelled) = tokio::sync::oneshot::channel::<()>();
        let mut cancel = Some(cancel);
        let window = w.window_handle().window_id();
        self.ins.replay_cancel = Some(cx.on_window_closed(move |_, closed| {
            if closed == window {
                drop(cancel.take());
            }
        }));
        let prompt = input.include_sensitive_headers.then(|| {
            // Identify the frozen candidate without exposing headers, paths or queries.
            let l = self.locale();
            let action = match (retry, edited) {
                (true, true) => l.text("Retry previous edit", "重试上次修改稿"),
                (true, false) => l.text("Retry original", "重试上次原件"),
                (false, true) => l.text("Send edited request", "发送修改稿"),
                (false, false) => l.text("Send original", "发送原件"),
            };
            let question = format!(
                "{action} · {}\n{}\n{}\n{}",
                identity.method,
                identity.address,
                identity.policy(l),
                l.text(
                    "Check custom fields and body before sending.",
                    "发送前请核对自定义字段和正文。"
                )
            );
            confirm::ask(&question, self.locale(), w, cx)
        });
        let b = self.backend.clone();
        let runtime = self.runtime.clone();
        cx.spawn_in(w, async move |this, cx| {
            if let Some(response) = prompt {
                let confirmed = response.await;
                let ready = this.update_in(cx, |s, w, cx| {
                    if s.ins.replay_sequence != seq || s.ins.replay.as_ref() != Some(&editor) {
                        return false;
                    }
                    if !confirmed {
                        s.ins.sending = false;
                        s.ins.replay_cancel = None;
                        editor.update(cx, |e, cx| e.cancel(false, w, cx));
                        cx.notify();
                        return false;
                    }
                    editor.update(cx, |e, cx| e.sending(cx));
                    true
                });
                if !matches!(ready, Ok(true)) {
                    return;
                }
            }
            let job = runtime.spawn(async move {
                tokio::select! {
                    biased;
                    _=cancelled=>None,
                    result=commands::proxy::replay_in_generation(&b.state,input,dataset)=>{
                        if result.is_ok(){b.notify_traffic_changed();}
                        Some(result)
                    }
                }
            });
            let response = job.await.unwrap_or(Some(Err(ReplayFailure::Interrupted)));
            if let Err(error) = this.update_in(cx, |s, w, cx| {
                if s.ins.replay_sequence != seq || s.ins.replay.as_ref() != Some(&editor) {
                    return;
                }
                s.ins.sending = false;
                s.ins.replay_cancel = None;
                match response {
                    Some(Ok(record)) => {
                        s.resolve_replay(dataset, chain, w, cx);
                        editor.update(cx, |e, cx| e.show_result(Some(Arc::new(record)), w, cx));
                        s.refresh(w, cx);
                    }
                    Some(Err(reason)) => {
                        let notice = failure_notice(reason, edited);
                        editor.update(cx, |e, cx| e.failed(attempt, notice, w, cx));
                        let [en, zh] = notice.title;
                        let issue = Issue::localized(Fault::Event, en, zh)
                            .guidance(notice.guidance[0], notice.guidance[1])
                            .for_replay(dataset, chain);
                        s.record_issue(issue, s.route == Route::Proxy && s.replaying(), w, cx);
                    }
                    None => {}
                }
                cx.notify();
            }) {
                eprintln!("Replay window closed: {error}");
            }
        })
        .detach();
        cx.notify();
    }
}
