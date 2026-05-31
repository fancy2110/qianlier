// TODO: Enable when imports are fixed — see mock_data.rs for full implementation
// pub mod mock_data;
pub mod traffic;
pub mod traffic_store;

#[derive(Debug, Clone)]
pub struct Host {
    pub ip: String,
    pub port: u16,
}
