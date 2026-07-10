use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use bytes::Bytes;
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tunnel_core::framing::{FrameHeader, FrameType, StreamFrame, StreamOpen};

const FRAME_HEADER_SIZE: usize = 6;
const DEFAULT_BIND: &str = "127.0.0.1:9843";
const DEFAULT_DEVICE: &str = "android-dev";
const STEP_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
struct Options {
    bind: SocketAddr,
    expected_device: String,
    once: bool,
}

impl Options {
    fn parse() -> anyhow::Result<Self> {
        let mut bind = DEFAULT_BIND.parse()?;
        let mut expected_device = DEFAULT_DEVICE.to_string();
        let mut once = false;
        let mut args = std::env::args().skip(1);

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--bind" => {
                    bind = args
                        .next()
                        .context("--bind requires an IP:PORT value")?
                        .parse()
                        .context("invalid --bind address")?;
                }
                "--device" => {
                    expected_device = args.next().context("--device requires an id")?;
                }
                "--once" => once = true,
                "--help" | "-h" => {
                    println!(
                        "Usage: tunnel-validator [--bind IP:PORT] [--device ID] [--once]\n\
                         Defaults: --bind {DEFAULT_BIND} --device {DEFAULT_DEVICE}"
                    );
                    std::process::exit(0);
                }
                other => anyhow::bail!("unknown argument: {other}"),
            }
        }

        Ok(Self {
            bind,
            expected_device,
            once,
        })
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let options = Options::parse()?;
    let tls_acceptor = build_tls_acceptor()?;
    let listener = TcpListener::bind(options.bind)
        .await
        .with_context(|| format!("failed to bind {}", options.bind))?;

    println!(
        "LISTENING bind={} tls=self-signed expected_device={}",
        options.bind, options.expected_device
    );

    loop {
        let (stream, peer) = listener.accept().await?;
        println!("TCP_ACCEPT peer={peer}");
        match validate_connection(stream, peer, &tls_acceptor, &options.expected_device).await {
            Ok(()) if options.once => {
                println!("PASS android_to_desktop=true");
                return Ok(());
            }
            Ok(()) => println!("CONNECTION_CLOSED peer={peer}"),
            Err(error) => eprintln!("FAIL peer={peer} error={error:#}"),
        }
    }
}

fn build_tls_acceptor() -> anyhow::Result<TlsAcceptor> {
    let generated = rcgen::generate_simple_self_signed(vec!["qianlier.local".to_string()])?;
    let cert = generated.cert.der().clone();
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(generated.key_pair.serialize_der().into());
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}

async fn validate_connection(
    stream: TcpStream,
    peer: SocketAddr,
    tls_acceptor: &TlsAcceptor,
    expected_device: &str,
) -> anyhow::Result<()> {
    let mut stream = timeout(STEP_TIMEOUT, tls_acceptor.accept(stream))
        .await
        .context("TLS handshake timed out")??;
    println!("TLS_OK peer={peer}");

    let (header, payload) = read_frame(&mut stream).await?;
    if header.frame_type != FrameType::Control {
        anyhow::bail!("first frame is not a device claim");
    }
    let claim: serde_json::Value = serde_json::from_slice(&payload)?;
    let device = claim
        .get("device_id")
        .and_then(serde_json::Value::as_str)
        .context("device claim has no device_id")?;
    if device != expected_device {
        anyhow::bail!("unexpected device {device}; expected {expected_device}");
    }
    println!("DEVICE_CLAIM device={device}");

    loop {
        let (header, payload) = read_frame(&mut stream).await?;
        match header.frame_type {
            FrameType::Stream => {
                let frame = StreamFrame::decode(payload).context("invalid stream frame")?;
                if frame.flags.contains(tunnel_core::framing::StreamFlags::SYN) {
                    let open = StreamOpen::decode_from_bytes(&frame.payload)
                        .context("invalid stream-open payload")?;
                    println!(
                        "STREAM_OPEN device={} stream={} kind={:?} target={}:{}",
                        device,
                        frame.stream_id,
                        open.stream_type,
                        open.target.host,
                        open.target.port
                    );
                    return Ok(());
                }
                println!(
                    "STREAM_DATA device={} stream={} bytes={}",
                    device,
                    frame.stream_id,
                    frame.payload.len()
                );
            }
            FrameType::Control => println!("CONTROL device={device} bytes={}", payload.len()),
            FrameType::Padding => println!("PADDING device={device} bytes={}", payload.len()),
        }
    }
}

async fn read_frame(stream: &mut TlsStream<TcpStream>) -> anyhow::Result<(FrameHeader, Bytes)> {
    let mut header_bytes = [0_u8; FRAME_HEADER_SIZE];
    timeout(STEP_TIMEOUT, stream.read_exact(&mut header_bytes))
        .await
        .context("frame header timed out")??;
    let header = FrameHeader::decode(&mut Bytes::copy_from_slice(&header_bytes))
        .context("invalid frame header")?;

    let mut payload = vec![0_u8; header.payload_length as usize];
    timeout(STEP_TIMEOUT, stream.read_exact(&mut payload))
        .await
        .context("frame payload timed out")??;
    Ok((header, Bytes::from(payload)))
}
