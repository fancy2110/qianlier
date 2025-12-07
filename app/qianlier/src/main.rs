use gpui::{prelude::*, *};
use gpui_component_assets::Assets;
use qianlier::*;

pub struct Qianlier {
    content: Entity<WelcomeStory>,
    _subscriptions: Vec<Subscription>,
}

impl Qianlier {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _subscriptions = vec![];

        Self {
            content: WelcomeStory::view(window, cx),
            _subscriptions,
        }
    }

    fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }
}

impl Render for Qianlier {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.content.clone()
    }
}

fn main() {
    let app = Application::new().with_assets(Assets);

    app.run(move |cx| {
        qianlier::init(cx);

        qianlier::create_new_window("Qianlier", move |window, cx| Qianlier::view(window, cx), cx);
    });
}
