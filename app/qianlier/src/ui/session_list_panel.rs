use std::{ops::Range, rc::Rc};

use gpui::{
    App, AppContext, Context, Div, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    ParentElement, Pixels, Render, ScrollStrategy, Size, Styled, Subscription, Window, div, px,
    size,
};
use gpui_component::{
    ActiveTheme as _, List, Selectable, Sizable, VirtualListScrollHandle,
    button::{Button, ButtonGroup},
    divider::Divider,
    h_flex,
    scroll::{Scrollbar, ScrollbarAxis, ScrollbarState},
    v_flex, v_virtual_list,
};

use crate::{model::Session, ui::session_list::SessionList};

/// SessionPanel is a panel that displays a list of sessions.
/// include the basic functionality of a panel.
/// 1. show the list of sessions
/// 2. allow user filt session with keyword
pub struct SessionPanel {
    focus_handle: FocusHandle,
    session_list: Entity<List<SessionList>>,
    selected_session: Option<Rc<Session>>,
    _subscriptions: Vec<Subscription>,
}

const ITEM_SIZE: Size<Pixels> = size(px(100.), px(30.));

impl SessionPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut App) -> Self {
        let items = (0..5000)
            .map(|i| {
                Rc::new(Session::Http {
                    title: format!("Item {}", i),
                })
            })
            .collect::<Vec<_>>();

        let delegate = SessionList::new(vec![], items);
        // delegate.extend_more(100);

        let session_list = cx.new(|cx| List::new(delegate, window, cx));

        Self {
            focus_handle: cx.focus_handle(),
            session_list,
            selected_session: None,
            _subscriptions: vec![],
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }
}

impl Focusable for SessionPanel {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SessionPanel {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        v_flex()
            .track_focus(&self.focus_handle)
            // .on_action(cx.listener(Self::selected_session))
            .size_full()
            .gap_4()
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(self.session_list.clone()),
            )
    }
}
