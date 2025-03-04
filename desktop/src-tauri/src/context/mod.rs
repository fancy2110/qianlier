use byte_pool::Block;
use tauri::{ipc::Channel, AppHandle, Manager, WindowEvent};

use crate::server::{event::ConnectEvent, Server};

pub const TUNNEL_MODE_IN: &str = "IN";
pub const TUNNEL_MODE_OUT: &str = "OUT";


pub struct Runtime {
    pub events: Option<Channel<ConnectEvent>>,
    pub server: Option<Server>,
}

impl Runtime {
    pub const fn new() -> Self {
        Self {
            events: None,
            server: None,
        }
    }
}
