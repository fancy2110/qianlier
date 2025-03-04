mod packet;
mod server;
mod tunnel;

use byte_pool::Block;
use packet::UdpPacket;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::sync::mpsc::channel;
use tokio::sync::mpsc::Receiver;
use tokio::sync::mpsc::Sender;

pub const UDP_PACKET_SIZE: usize = 1500;

type PooledBuffer = Block<'static, Vec<u8>>;

pub enum UdpMessage {
    Packet(UdpPacket),
    Quit,
}

pub type UdpSender = Sender<UdpMessage>;
pub type UdpReceiver = Receiver<UdpMessage>;

#[derive(Debug, Clone)]
pub struct UdpServer(Arc<Mutex<State>>);

#[derive(Debug)]
struct State {
    addr: SocketAddr,
    active: bool,
    in_udp_sender: UdpSender,
    udp_receiver: Option<UdpReceiver>,
}
