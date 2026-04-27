use gpui::{App, Global};

pub struct ProxyService {
    running: bool,
}

impl Global for ProxyService {}

impl ProxyService {
    pub fn init(cx: &mut App) {
        cx.set_global::<ProxyService>(ProxyService { running: false });
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn global_mut(cx: &mut App) -> &mut Self {
        cx.global_mut::<Self>()
    }

    pub fn is_running(&self) -> bool {
        self.running
    }
}
