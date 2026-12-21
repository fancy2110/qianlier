#[cfg(test)]
mod tests;

use super::*;

impl Workspace {
    pub(super) fn copy_curl(&self, w: &mut Window, cx: &mut Cx) {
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
            w.push_notification(reason, cx);
            return;
        };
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
                && let Err(error) = this.update_in(cx, |s, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(command));
                    s.proxy_feedback(s.t("Copied cURL", "已复制 cURL"), cx);
                })
            {
                eprintln!("Clipboard window closed: {error}");
            }
        })
        .detach();
    }
}

mod editor;
mod thread;
pub(super) use thread::{Difference, Threads};

impl Workspace {
    pub(crate) fn replay_selected(&self, w: &mut Window, cx: &mut Cx) {
        if self.ins.sending || w.has_active_dialog(cx) {
            return;
        }
        let Some(record) = self.ins.record.as_ref().and_then(|r| r.as_proxy()) else {
            w.push_notification(
                self.t("Select a proxy session first.", "请先选择代理会话。"),
                cx,
            );
            return;
        };
        editor::open(record, self.locale(), w, cx);
    }

    fn send_replay(
        &mut self,
        input: commands::proxy::ReplayRequestInput,
        address: String,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.ins.sending || self.ins.selected != input.source_id {
            return;
        }
        let (cancel, cancelled) = tokio::sync::oneshot::channel::<()>();
        // The subscription owns the only sender. Dropping it cancels the
        // request even if a host retains this workspace after closing its window.
        let window = w.window_handle().window_id();
        let mut cancel = Some(cancel);
        self.ins.replay_cancel = Some(cx.on_window_closed(move |_, closed| {
            if closed == window {
                drop(cancel.take());
            }
        }));
        self.ins.show_details = true;
        self.ins.sending = true;
        cx.notify();
        let backend = self.backend.clone();
        let sensitive = input.include_sensitive_headers;
        let epoch = self.ins.selection_epoch;
        // The shared native prompt drops the future on cancel. The receiver
        // therefore clears the pending state for cancel, failure and success.
        let (sent, done) = tokio::sync::oneshot::channel();
        let send = async move {
            // Poll cancellation first, including before a delayed credential
            // confirmation can start a request for a discarded selection.
            let result = tokio::select! {
                biased;
                _ = cancelled => return Ok(()),
                response = commands::proxy::replay_request(&backend.state, input) => response?,
            };
            let id = result.as_proxy().ok_or("Missing replay record")?.id.clone();
            backend.notify_traffic_changed();
            if sent.send(id).is_err() {
                return Err("Replay view closed".into());
            }
            Ok(())
        };
        if sensitive {
            let question = match self.locale() {
                Locale::En => format!("Send credentials to {address}?"),
                Locale::ZhCn => format!("将凭据发送至 {address}？"),
            };
            self.confirm(&question, w, cx, send);
        } else {
            self.command(w, cx, send);
        }
        self.run(
            w,
            cx,
            async move { Ok(done.await.ok()) },
            move |s, id, w, cx| {
                // Keep the submit guard until the previous send has exited.
                s.ins.sending = false;
                if s.ins.replay_cancel.take().is_some()
                    && let Some(id) = id
                    && s.route == Route::Proxy
                    && s.ins.selection_epoch == epoch
                {
                    s.open_detail(id, true, w, cx);
                }
            },
        );
    }
}
