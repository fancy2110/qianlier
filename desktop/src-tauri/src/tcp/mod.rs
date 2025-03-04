mod server;
mod tunnel;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::mpsc::error::SendTimeoutError;
use tokio::sync::mpsc::{channel, Receiver, Sender};

#[derive(Debug, PartialEq, Eq)]
pub enum TransferError {
    InternalError,
    TimeoutError,
}

pub enum TcpMessage {
    Request(TcpStream),
    Quit,
}

pub type TcpSender = Sender<TcpMessage>;
pub type TcpReceiver = Receiver<TcpMessage>;

#[derive(Debug, Clone)]
pub struct TcpServer {
    state: Arc<Mutex<State>>,
}

#[derive(Debug)]
struct State {
    addr: SocketAddr,
    tcp_sender: TcpSender,
    tcp_receiver: Option<TcpReceiver>,
    active: bool,
    terminated: bool,
}
