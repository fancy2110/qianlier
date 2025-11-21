use gpui::{App, Global};

pub struct Service {
    // Service fields
    pub is_active: bool,
}

impl Global for Service {}

impl Service {
    pub fn init(cx: &mut App) {
        let service = Service::new();
        cx.set_global::<Service>(service);
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn global_mut(cx: &mut App) -> &mut Self {
        cx.global_mut::<Self>()
    }

    // Service methods
    //
    pub fn new() -> Self {
        Self {
            is_active: false,
            // Initialize fields
        }
    }

    /// Start the service.
    pub fn connect(&mut self) {
        self.is_active = true;
    }

    pub fn disconnect(&mut self) {
        self.is_active = false;
    }
}
