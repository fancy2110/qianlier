/// Session type
/// descripe all information about specific connection protocol
pub enum Session {
    Http { title: String },
    Tcp,
    Udp,
}

pub struct Host {
    pub ip: String,
    pub port: u16,
}
