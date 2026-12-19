//! Exercise the actual backend relay and registry in a disposable child HOME.
use super::*;
use crate::{Backend, commands::tunnel::*, settings::DaoSettings};
use std::{env, fs, process::Command, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{sleep, timeout},
};
use tokio_rustls::{TlsConnector, client::TlsStream};
use tunnel_core::types::DeviceId;
type Client = TlsStream<TcpStream>;

fn isolate(scenario: &'static str) {
    const CHILD: &str = "QIANLIER_LOOPBACK_HOME";
    if let Some(root) = env::var_os(CHILD) {
        let path = std::path::PathBuf::from(root);
        assert_eq!(
            path.parent(),
            Some(env::temp_dir().canonicalize().unwrap().as_path())
        );
        assert_eq!(env::current_dir().unwrap(), path);
        for dir in [dirs::home_dir(), dirs::data_dir(), dirs::config_dir()] {
            assert!(dir.unwrap().starts_with(&path));
        }
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            timeout(Duration::from_secs(10), exercise(scenario))
                .await
                .expect("bounded tunnel scenario");
        });
        fs::write("passed", []).unwrap();
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let output = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--nocapture",
        ])
        .env(CHILD, &home)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".data"))
        .current_dir(&home)
        .output()
        .unwrap();
    assert!(
        output.status.success() && home.join("passed").exists(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn revoke_closes_tcp_and_refuses_reconnect() {
    isolate("revoke")
}
#[test]
fn stop_releases_listener_and_existing_connections() {
    isolate("stop")
}
#[test]
fn same_device_same_stream_id_routes_independently() {
    isolate("parallel")
}
#[test]
fn real_data_reaches_store_and_normal_disconnect_can_reconnect() {
    isolate("data")
}

async fn send(client: &mut Client, flags: u8, data: &[u8]) {
    let mut frame = vec![u8::from(flags != 0), 0, 0];
    frame.extend_from_slice(&((data.len() + if flags == 0 { 0 } else { 4 }) as u16).to_be_bytes());
    frame.push(0);
    if flags != 0 {
        frame.extend_from_slice(&[0, 1, flags, 0]);
    }
    frame.extend_from_slice(data);
    client.write_all(&frame).await.unwrap();
}
async fn connect(addr: SocketAddr, tls: &TlsConnector) -> Client {
    let stream = TcpStream::connect(addr).await.unwrap();
    let mut client = tls
        .connect("qianlier.local".try_into().unwrap(), stream)
        .await
        .unwrap();
    send(&mut client, 0, br#"{"device_id":"loop-test"}"#).await;
    client
}
async fn open(client: &mut Client) -> TcpStream {
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let payload = serde_json::json!({"stream_type":"TcpConnect","target":{"host":"127.0.0.1","port":server.local_addr().unwrap().port()}});
    send(client, 1, payload.to_string().as_bytes()).await;
    server.accept().await.unwrap().0
}
async fn closed(socket: &mut (impl AsyncReadExt + Unpin)) {
    let result = timeout(Duration::from_secs(1), socket.read_u8())
        .await
        .expect("connection still open");
    assert!(
        matches!(result,Err(e) if matches!(e.kind(),std::io::ErrorKind::UnexpectedEof|std::io::ErrorKind::ConnectionReset|std::io::ErrorKind::BrokenPipe))
    );
}
async fn exchange(client: &mut Client, server: &mut TcpStream, byte: u8) {
    send(client, 2, &[byte]).await;
    assert_eq!(
        timeout(Duration::from_secs(1), server.read_u8())
            .await
            .expect("wrong upstream")
            .unwrap(),
        byte
    );
    server.write_u8(byte + 1).await.unwrap();
    let mut frame = [0u8; 11];
    timeout(Duration::from_secs(1), client.read_exact(&mut frame))
        .await
        .expect("wrong downstream")
        .unwrap();
    assert_eq!(frame[0], 1);
    assert_eq!(frame[6..], [0, 1, 2, 0, byte + 1]);
}
async fn exercise(scenario: &str) {
    let backend = Backend::start(
        DaoSettings {
            network_mode: crate::settings::NetworkMode::Proxy,
            body_spill_enabled: false,
            ..Default::default()
        },
        false,
    );
    let gateway = &backend.gateway;
    let sessions = gateway.session_manager();
    let cert = rcgen::generate_simple_self_signed(vec!["qianlier.local".into()]).unwrap();
    fs::write("cert.pem", cert.cert.pem()).unwrap();
    fs::write("key.pem", cert.key_pair.serialize_pem()).unwrap();
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = occupied.local_addr().unwrap();
    let input = || StartTunnelGatewayInput {
        host: addr.ip().to_string(),
        port: addr.port(),
    };
    {
        let mut config = gateway.config.write().unwrap();
        config.cert_path = Some("cert.pem".into());
        config.key_path = Some("key.pem".into());
    }
    assert!(
        start_tunnel_gateway(input(), gateway, &sessions)
            .await
            .is_err()
    );
    drop(occupied);
    start_tunnel_gateway(input(), gateway, &sessions)
        .await
        .unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert.cert.der().clone()).unwrap();
    let tls = TlsConnector::from(Arc::new(
        rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    ));
    let code = start_tunnel_pairing(gateway, &sessions).await.unwrap().code;
    let device = DeviceId("loop-test".into());
    let confirm = || ConfirmPairingInput {
        code: code.clone(),
        device_id: device.0.clone(),
        device_name: "Lab".into(),
        public_key_hex: None,
    };
    confirm_tunnel_pairing(confirm(), &sessions).await.unwrap();
    assert!(confirm_tunnel_pairing(confirm(), &sessions).await.is_err());
    let persisted = || {
        SessionManager::with_data_dir(crate::settings::config_dir()).is_device_authorized(&device)
    };
    assert!(persisted());

    let mut a = connect(addr, &tls).await;
    let mut first = open(&mut a).await;
    exchange(&mut a, &mut first, 11).await;
    while backend.state.traffic_store.lock().await.is_empty() {
        sleep(Duration::from_millis(5)).await;
    }
    let id = sessions.active_sessions()[0].session_id.clone();
    {
        let store = backend.state.traffic_store.lock().await;
        let record = store.hot_records()[0].as_proxy().unwrap();
        assert!(matches!(
            record.metadata.source,
            proxy::TrafficSource::Tunnel
        ));
        assert_eq!(record.metadata.device_name.as_deref(), Some("Lab"));
        assert_eq!(
            record.metadata.device_id.as_deref(),
            Some(device.0.as_str())
        );
        assert_eq!(
            record.metadata.connection_id.as_deref(),
            Some(id.0.as_str())
        );
        assert_eq!(record.request.uri, first.local_addr().unwrap().to_string());
    }
    match scenario {
        "revoke" => {
            let mut b = connect(addr, &tls).await;
            let mut second = open(&mut b).await;
            revoke_tunnel_device(device.0.clone(), &sessions)
                .await
                .unwrap();
            assert!(!persisted());
            closed(&mut a).await;
            closed(&mut b).await;
            closed(&mut first).await;
            closed(&mut second).await;
            closed(&mut connect(addr, &tls).await).await;
            assert!(sessions.active_sessions().is_empty());
        }
        "stop" => {
            let mut pending = TcpStream::connect(addr).await.unwrap();
            let stale = start_tunnel_pairing(gateway, &sessions).await.unwrap();
            gateway.stop().await;
            closed(&mut a).await;
            closed(&mut first).await;
            closed(&mut pending).await;
            assert!(sessions.active_pairings().is_empty());
            assert!(
                sessions
                    .confirm_pairing(&stale.code, DeviceId("stale".into()), "Stale".into(), None)
                    .is_err()
            );
            assert!(sessions.active_sessions().is_empty());
            assert!(persisted());
            start_tunnel_gateway(input(), gateway, &sessions)
                .await
                .unwrap();
            let mut b = connect(addr, &tls).await;
            let mut second = open(&mut b).await;
            exchange(&mut b, &mut second, 12).await;
        }
        "parallel" => {
            let mut b = connect(addr, &tls).await;
            let mut second = open(&mut b).await;
            exchange(&mut a, &mut first, 13).await;
            exchange(&mut b, &mut second, 14).await;
            let dto = get_tunnel_gateway_status(gateway, &sessions).await.unwrap();
            assert_eq!(dto.devices.len(), 1);
            let d = &dto.devices[0];
            assert_eq!(d.session_count, 2);
            assert!(revoke_current_device(d.device_id.clone(), Some("stale"), &sessions).is_err());
            assert_eq!(
                (d.active_streams, d.bytes_received, d.bytes_sent),
                (2, 3, 3)
            );
            drop(a);
            closed(&mut first).await;
            exchange(&mut b, &mut second, 15).await;
        }
        _ => {
            let live = sessions.active_sessions();
            assert_eq!(
                (
                    live[0].active_streams,
                    live[0].bytes_recv,
                    live[0].bytes_sent
                ),
                (1, 1, 1)
            );
            send(&mut a, 4, &[]).await;
            closed(&mut first).await;
            first.shutdown().await.unwrap();
            while sessions.active_sessions()[0].active_streams != 0 {
                sleep(Duration::from_millis(5)).await;
            }
            drop(a);
            while !sessions.active_sessions().is_empty() {
                sleep(Duration::from_millis(5)).await;
            }
            assert!(persisted());
            let mut b = connect(addr, &tls).await;
            let mut second = open(&mut b).await;
            exchange(&mut b, &mut second, 16).await;
            assert_ne!(sessions.active_sessions()[0].session_id, id);
        }
    }
    gateway.stop().await;
    assert!(TcpListener::bind(addr).is_ok());
}
