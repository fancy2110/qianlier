pub mod traffic;
pub mod traffic_store;

#[derive(Debug, Clone)]
pub struct Host {
    pub ip: String,
    pub port: u16,
}
