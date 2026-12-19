//! Window-local preferences. Only the host owns recovery and shutdown.
use super::*;
use gpui_kit::component::{checkbox::Checkbox, radio::Radio, scroll::ScrollableElement};
use qianlier::settings::NetworkMode;

mod certificate;
mod form;
mod system;
#[cfg(test)]
mod tests;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    Proxy,
    Storage,
    Certificate,
    System,
}

#[derive(Default)]
pub(crate) struct State {
    page: Page,
    form: Option<form::Form>,
    restart: bool,
    certificate: certificate::Certificate,
    system: system::System,
    changing_mode: bool,
}

impl Panel for State {
    fn enter(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        if s.pages.settings.form.is_none() {
            s.pages.settings.form = Some(form::Form::new(&s.settings, w, cx));
            cx.subscribe_in(&cx.entity(), w, |s, _, event: &WorkspaceEvent, w, cx| {
                let state = &mut s.pages.settings;
                match event {
                    WorkspaceEvent::SettingsSaved { restart_required } => {
                        state.restart = *restart_required;
                        if let Some(form) = &mut state.form {
                            form.sync(&s.settings, w, cx);
                        }
                    }
                    WorkspaceEvent::Notice(message) => {
                        if let Some(form) = &mut state.form {
                            form.notice(message);
                        }
                    }
                    WorkspaceEvent::ServiceChanged(status) => {
                        if status == "Idle" || status.starts_with("Failed") {
                            state.restart = false;
                        }
                    }
                    _ => return,
                }
                cx.notify();
            })
            .detach();
        } else if let Some(form) = &mut s.pages.settings.form {
            form.sync(&s.settings, w, cx);
        }
        Self::select(s, s.pages.settings.page, w, cx);
    }

    fn render(&self, s: &Workspace, _: &mut Window, cx: &mut Cx) -> AnyElement {
        let mut navigation = h_flex()
            .flex_wrap()
            .gap_1()
            .p_2()
            .flex_shrink_0()
            .border_b_1()
            .border_color(cx.theme().border);
        for (page, id, en, zh) in [
            (Page::Proxy, "settings-proxy", "Connection", "连接"),
            (
                Page::Storage,
                "settings-storage",
                "Body & storage",
                "正文与存储",
            ),
            (Page::Certificate, "settings-ca", "Certificates", "证书"),
            (Page::System, "settings-system", "System proxy", "系统代理"),
        ] {
            navigation = navigation.child(
                button(id, s.t(en, zh))
                    .selected(page == self.page)
                    .on_click(cx.listener(move |s, _, w, cx| Self::select(s, page, w, cx))),
            );
        }
        let Some(form) = &self.form else {
            return navigation.into_any_element();
        };
        let mut body = v_flex().max_w(rems(48.)).gap_3().p_4().flex_shrink_0();
        body = match self.page {
            Page::Proxy => body.child(self.mode(s, cx)).child(form.connection(s, cx)),
            Page::Storage => body.child(form.storage(s, cx)),
            Page::Certificate => body.child(self.certificate.render(s, cx)),
            Page::System => body.child(self.system.render(s, cx)),
        };
        v_flex()
            .size_full()
            .min_h_0()
            .child(navigation)
            .child(div().flex_1().min_h_0().overflow_y_scrollbar().child(body))
            .when(matches!(self.page, Page::Proxy | Page::Storage), |v| {
                v.child(form.footer(s, cx))
            })
            .into_any_element()
    }
}

impl State {
    fn select(s: &mut Workspace, page: Page, w: &mut Window, cx: &mut Cx) {
        s.pages.settings.page = page;
        match page {
            Page::Certificate => certificate::Certificate::refresh(s, w, cx),
            Page::System => system::System::refresh(s, w, cx),
            _ => {}
        }
        cx.notify();
    }

    fn mode(&self, s: &Workspace, cx: &mut Cx) -> Div {
        let locked = s.status == "Running" || s.transitioning();
        let mut row = h_flex()
            .gap_3()
            .flex_wrap()
            .child(heading(s.t("Network mode", "网络模式")));
        for (mode, id, label) in [
            (NetworkMode::Proxy, "mode-proxy", s.t("Proxy", "代理")),
            (NetworkMode::Capture, "mode-capture", s.t("Capture", "抓包")),
        ] {
            row = row.child(
                Radio::new(id)
                    .label(label)
                    .checked(s.settings.network_mode == mode)
                    .disabled(locked || self.changing_mode)
                    .on_change(cx.listener(move |s, _, w, cx| {
                        if s.pages.settings.changing_mode || s.settings.network_mode == mode {
                            return;
                        }
                        s.pages.settings.changing_mode = true;
                        let b = s.backend.clone();
                        s.run(
                            w,
                            cx,
                            async move {
                                let result =
                                    commands::settings::set_network_mode(&b.state, mode).await;
                                Ok((result, commands::settings::get_settings(&b.state).await))
                            },
                            |s, (result, settings), w, cx| {
                                s.pages.settings.changing_mode = false;
                                match result.and(settings) {
                                    Ok(settings) => s.settings = settings,
                                    Err(error) => notice(error, w, cx),
                                }
                            },
                        );
                        cx.notify();
                    })),
            );
        }
        v_flex().gap_1().child(row).child(hint(
            if locked {
                s.t(
                    "Stop the service before switching modes.",
                    "请先停止服务再切换模式。",
                )
            } else {
                s.t(
                    "Mode changes are saved immediately. Start the service from its sidebar page.",
                    "模式更改立即保存。请从侧栏进入相应页面启动服务。",
                )
            },
            cx,
        ))
    }
}

fn heading(label: &'static str) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(label)
}

fn hint(label: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(label.into())
}

fn notice(error: String, w: &mut Window, cx: &mut Cx) {
    cx.emit(WorkspaceEvent::Notice(error.clone()));
    w.push_notification(error, cx);
}
