//! Retained route state is owned by the window. Each module may allocate
//! input entities on entry, and schedule work through Workspace::run.
use super::*;

// Route-level controls stay outside the scrolling document.
fn command_bar(w: &Window, cx: &App) -> Div {
    use gpui_kit::base::ElementExt as _;
    h_flex()
        .on_prepaint(Workspace::protect_toolbar)
        .flex_shrink_0()
        .flex_wrap()
        .gap_2()
        .px_3()
        .py_1()
        .when(w.viewport_size().height >= w.rem_size() * 22., |bar| {
            bar.min_h_12()
        })
        .border_b_1()
        .border_color(cx.theme().border)
}

// TabBar assigns positional tab IDs. Keep the stable command IDs and
// the individual keyboard handlers when grouping route choices.
fn choices(id: &'static str, w: &Window) -> ButtonGroup {
    ButtonGroup::new(id)
        .small()
        .when(w.viewport_size().width < w.rem_size() * 43., |group| {
            group.compact()
        })
}

fn section(cx: &App) -> Div {
    v_flex()
        .gap_2()
        .border_t_1()
        .border_color(cx.theme().border)
        .pt_4()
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
    pub(super) fn content(
        &mut self,
        w: &mut Window,
        cx: &mut Cx,
        details_focus: &gpui_kit::FocusHandle,
    ) -> AnyElement {
        match self.route {
            Route::Proxy => self.workbench_with_details_focus(w, cx, Some(details_focus)),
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
