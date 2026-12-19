#[cfg(test)]
mod tests;

use super::*;

impl Workspace {
    pub(super) fn copy_curl(&self, w: &mut Window, cx: &mut Cx) {
        let Some(record) = self.ins.record.as_ref().and_then(|r| r.as_proxy()) else {
            return;
        };
        let Ok(command) = body::curl(record) else {
            w.push_notification(
                self.t(
                    "Invalid HTTP request. Nothing copied.",
                    "HTTP 请求无效，未复制。",
                ),
                cx,
            );
            return;
        };
        let answer = w.prompt(PromptLevel::Warning,
            self.t("Copy request as cURL?", "将请求复制为 cURL？"),
            Some(self.t("The URL, headers and captured text body may contain secrets. Known credential fields and binary bodies are omitted.",
                "网址、请求头和已捕获的文本正文可能含有敏感信息。将省略已知凭据字段和二进制正文。")),
            &[self.t("Cancel","取消"),self.t("Copy","复制")],cx);
        cx.spawn_in(w, async move |this, cx| {
            if answer.await == Ok(1)
                && let Err(error) = this.update_in(cx, |s, w, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(command));
                    w.push_notification(s.t("Copied cURL", "已复制 cURL"), cx);
                })
            {
                eprintln!("Clipboard window closed: {error}");
            }
        })
        .detach();
    }
}
