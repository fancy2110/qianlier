//! Retained route state is owned by the window. Each module may allocate
//! input entities on entry, and schedule work through Workspace::run.
use super::*;

// Route-level controls stay outside the scrolling document.
fn command_bar(cx: &App) -> Div {
    h_flex()
        .flex_shrink_0()
        .flex_wrap()
        .gap_1()
        .px_3()
        .py_2()
        .border_b_1()
        .border_color(cx.theme().border)
}

fn section(cx: &App) -> Div {
    v_flex()
        .gap_2()
        .border_t_1()
        .border_color(cx.theme().border)
        .pt_3()
}

fn caption(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

pub(crate) mod capture;
pub(crate) mod devices;
pub(crate) mod rules;
pub(crate) mod settings;
pub(crate) mod vpn;

#[derive(Default)]
pub(crate) struct Pages {
    pub capture: capture::State,
    pub rules: rules::State,
    pub devices: devices::State,
    pub settings: settings::State,
    pub vpn: vpn::State,
}

pub(crate) trait Panel: Default {
    fn enter(_s: &mut Workspace, _w: &mut Window, _cx: &mut Cx) {}
    fn render(&self, s: &Workspace, _w: &mut Window, cx: &mut Cx) -> AnyElement {
        div()
            .p_4()
            .text_color(cx.theme().muted_foreground)
            .child(s.t("Unavailable in this build", "此版本暂未提供该功能"))
            .into_any_element()
    }
}

impl Workspace {
    pub(super) fn enter(&mut self, w: &mut Window, cx: &mut Cx) {
        match self.route {
            Route::Proxy => {
                self.refresh_devices(cx);
                self.refresh_system(true, w, cx);
            }
            Route::Capture => capture::State::enter(self, w, cx),
            Route::Breakpoints | Route::Rewrite | Route::Scripts => {
                rules::State::enter(self, w, cx)
            }
            Route::Devices => devices::State::enter(self, w, cx),
            Route::Settings => settings::State::enter(self, w, cx),
            Route::Vpn => vpn::State::enter(self, w, cx),
        }
    }
    pub(super) fn content(&mut self, w: &mut Window, cx: &mut Cx) -> AnyElement {
        match self.route {
            Route::Proxy => self.workbench(w, cx),
            Route::Capture => self.pages.capture.render(self, w, cx),
            Route::Breakpoints | Route::Rewrite | Route::Scripts => {
                self.pages.rules.render(self, w, cx)
            }
            Route::Devices => self.pages.devices.render(self, w, cx),
            Route::Settings => self.pages.settings.render(self, w, cx),
            Route::Vpn => self.pages.vpn.render(self, w, cx),
        }
    }
}
