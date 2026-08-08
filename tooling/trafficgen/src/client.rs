//! Synthetic proxy client.
//!
//! Speaks HTTP/1.1 to the proxy the same way a real client does — absolute-form
//! URIs for plain requests and a `CONNECT` handshake for tunnels — so the proxy
//! exercises its production ingress paths rather than a test-only shortcut.

use std::net::SocketAddr;

use anyhow::{Context, Result, bail};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Outcome of one client request as observed by the client itself.
pub struct ClientOutcome {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Send a request through the proxy using an absolute-form URI.
pub async fn send_via_proxy(
    proxy_addr: SocketAddr,
    method: &str,
    absolute_uri: &str,
    host_header: &str,
) -> Result<ClientOutcome> {
    let stream = tokio::net::TcpStream::connect(proxy_addr)
        .await
        .with_context(|| format!("connect to proxy at {proxy_addr}"))?;
    let io = hyper_util::rt::TokioIo::new(stream);

    let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
        .await
        .context("proxy handshake")?;
    tokio::spawn(async move {
        if let Err(error) = connection.await {
            eprintln!("proxy client connection ended: {error}");
        }
    });

    let request = http::Request::builder()
        .method(method)
        .uri(absolute_uri)
        .header("host", host_header)
        .header("user-agent", "Qianlier-Fixture/1.0")
        .header("accept", "*/*")
        .body(http_body_util::Empty::<bytes::Bytes>::new())
        .context("build proxy request")?;

    let response = sender
        .send_request(request)
        .await
        .with_context(|| format!("send {method} {absolute_uri} via proxy"))?;
    let status = response.status().as_u16();
    let body = http_body_util::BodyExt::collect(response.into_body())
        .await
        .context("collect response body")?
        .to_bytes()
        .to_vec();

    Ok(ClientOutcome { status, body })
}

/// Open a `CONNECT` tunnel through the proxy and echo one payload through it.
pub async fn send_via_connect(
    proxy_addr: SocketAddr,
    target: SocketAddr,
    payload: &[u8],
) -> Result<ClientOutcome> {
    let mut stream = tokio::net::TcpStream::connect(proxy_addr)
        .await
        .with_context(|| format!("connect to proxy at {proxy_addr}"))?;

    let request = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .context("write CONNECT request")?;

    let mut head = Vec::new();
    let mut byte = [0_u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        let read = stream.read(&mut byte).await.context("read CONNECT reply")?;
        if read == 0 {
            break;
        }
        head.push(byte[0]);
    }

    let head_text = String::from_utf8_lossy(&head);
    if !head_text.starts_with("HTTP/1.1 200") {
        bail!("unexpected CONNECT reply: {}", head_text.trim_end());
    }

    stream
        .write_all(payload)
        .await
        .context("write tunnel payload")?;
    let mut echoed = vec![0_u8; payload.len()];
    stream
        .read_exact(&mut echoed)
        .await
        .context("read echoed tunnel payload")?;

    Ok(ClientOutcome {
        status: 200,
        body: echoed,
    })
}

/// Start a TCP echo origin used as the `CONNECT` target.
pub async fn spawn_echo_origin() -> Result<SocketAddr> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .context("bind echo origin")?;
    let addr = listener.local_addr().context("echo origin addr")?;

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buffer = [0_u8; 4096];
                while let Ok(read) = stream.read(&mut buffer).await {
                    if read == 0 {
                        break;
                    }
                    if stream.write_all(&buffer[..read]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });

    Ok(addr)
}
