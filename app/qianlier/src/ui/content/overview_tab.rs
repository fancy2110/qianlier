use gpui::*;
use gpui::{
    Action, App, AppContext, Axis, Context, Entity, FocusHandle, Focusable, IntoElement,
    ParentElement, Render, Styled, Window,
};
use gpui_component::{AxisExt, h_flex, popup_menu::PopupMenuExt as _};
use gpui_component::{
    Sizable as _, Size,
    button::Button,
    checkbox::Checkbox,
    description_list::{DescriptionItem, DescriptionList},
    dock::PanelControl,
    text::TextView,
    v_flex,
};

const OVERVIEW_TITLE: &str = "Overview";

pub(super) struct OverviewPanel {
    focus_handle: FocusHandle,
    layout: Axis,
    items: Vec<(&'static str, &'static str, usize)>,
}

impl OverviewPanel {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let items = vec![
            ("Name", "GPUI Component", 1),
            (
                "Description",
                "UI components for building fantastic desktop application by using [GPUI](https://gpui.rs).\
                \n\n \
                Contains a lot of useful UI components, such as **Button**, **TextInput**, **Table**, **List**, **Dropdown**, **DatePicker** ... \
                \n\n \
                You can easily create your native desktop application by using GPUI Component.
                ",
                3,
            ),
            ("Version", "0.1.0", 1),
            ("License", "Apache-2.0", 1),
            ("Author", "Longbridge", 1),
            ("--", "--", 1),
            (
                "Repository",
                "https://github.com/longbridge/gpui-component",
                2,
            ),
            (
                "Category",
                "UI, Desktop, Framework",
                1,
            ),
            (
                "This is a long label for Platform",
                "macOS, Windows, Linux",
                1,
            ),
        ];

        Self {
            items,
            layout: Axis::Horizontal,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }
}

impl super::TabPanel for OverviewPanel {
    fn title() -> &'static str {
        OVERVIEW_TITLE
    }

    fn new_view(window: &mut Window, cx: &mut App) -> Entity<impl Render> {
        Self::view(window, cx)
    }
}

impl Focusable for OverviewPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for OverviewPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("overview_list")
            .p_4()
            .size_full()
            .gap_2()
            .child(
                DescriptionList::new()
                    .columns(3)
                    .layout(self.layout)
                    .bordered(true)
                    .with_size(Size::Medium)
                    .children(self.items.clone().into_iter().enumerate().map(
                        |(ix, (label, value, span))| {
                            if label == "--" {
                                return DescriptionItem::Divider;
                            }

                            DescriptionItem::new(label)
                                .value(TextView::markdown(ix, value, window, cx).into_any_element())
                                .span(span)
                        },
                    )),
            )
    }
}
