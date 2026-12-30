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
fn revoke_reports_failed_save_and_retries() {
    isolate("revoke-failed")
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
    if scenario == "certificate" {
        return certificate(&backend).await;
    }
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
        "revoke-failed" => {
            let other = DeviceId("kept".into());
            sessions
                .authorize_device(other.clone(), "Other".into())
                .unwrap();
            let path = crate::settings::config_dir().join("devices.json");
            let backup = path.with_extension("saved");
            fs::rename(&path, &backup).unwrap();
            fs::create_dir(&path).unwrap();
            let result = revoke_tunnel_device(device.0.clone(), &sessions).await;
            closed(&mut a).await;
            closed(&mut first).await;
            closed(&mut connect(addr, &tls).await).await;
            assert!(sessions.active_sessions().is_empty());
            assert!(!sessions.is_device_authorized(&device));
            assert!(bound_gateway_status(gateway, &sessions).unsaved_devices);
            assert_eq!(retry_device_save(&sessions), Err(RegistryError::Unsaved));
            fs::remove_dir(&path).unwrap();
            fs::rename(&backup, &path).unwrap();
            assert!(persisted());
            let error = result.unwrap_err();
            assert!(error.contains("Restarting") && error.contains("Retry"));
            assert!(!error.contains(&device.0) && !error.contains("devices.json"));
            retry_device_save(&sessions).unwrap();
            assert!(!bound_gateway_status(gateway, &sessions).unsaved_devices);
            let reloaded = SessionManager::with_data_dir(crate::settings::config_dir());
            assert!(!reloaded.is_device_authorized(&device));
            assert!(reloaded.is_device_authorized(&other));
            closed(&mut connect(addr, &tls).await).await;
        }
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
            let survivor = sessions
                .active_sessions()
                .into_iter()
                .find(|s| s.session_id != id)
                .unwrap()
                .session_id;
            drop(a);
            closed(&mut first).await;
            while sessions
                .active_sessions()
                .iter()
                .any(|s| s.session_id == id)
            {
                tokio::task::yield_now().await;
            }
            let remaining = sessions.active_sessions();
            assert_eq!(remaining.len(), 1);
            assert_eq!(remaining[0].session_id, survivor);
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

#[test]
fn certificate_listener_follows_runtime_and_skips_proxy_history() {
    isolate("certificate")
}

async fn certificate(backend: &Backend) {
    // Proxy normally starts its tunnel automatically. Pin that listener too.
    let free = || TcpListener::bind("127.0.0.1:0").unwrap();
    let first = free();
    let second = free();
    let https = free();
    let gateway = free();
    backend.gateway.config.write().unwrap().bind_policy = BindPolicy {
        host: "127.0.0.1".into(),
        port: gateway.local_addr().unwrap().port(),
    };
    let mut draft = DaoSettings {
        network_mode: crate::settings::NetworkMode::Proxy,
        http_port: Some(first.local_addr().unwrap().port()),
        https_port: Some(https.local_addr().unwrap().port()),
        ssl_proxying_enabled: false,
        storage_enabled: false,
        ..Default::default()
    };
    let lan = Some(std::net::Ipv4Addr::new(192, 0, 2, 10));
    let snapshot = || device_certificate(&backend.state, lan);
    let endpoint = |lan| async move {
        match device_certificate(&backend.state, lan).await {
            Certificate::Ready { url, .. } => url,
            _ => None,
        }
    };
    assert!(endpoint(lan).await.is_none());
    drop((first, https, gateway));
    backend
        .state
        .service
        .lock()
        .await
        .connect(&draft)
        .await
        .unwrap();
    assert!(endpoint(lan).await.is_none());
    let path = proxy::ca::RootCa::default_cert_path();
    assert!(!path.parent().unwrap().exists());
    assert!(matches!(snapshot().await, Certificate::Missing));
    assert!(!path.parent().unwrap().exists());
    let cert = rcgen::generate_simple_self_signed(vec!["test.invalid".into()]).unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, format!("{}extra", cert.cert.pem())).unwrap();
    assert!(endpoint(lan).await.is_none());
    fs::write(&path, cert.cert.pem()).unwrap();
    let Certificate::Ready { pem, .. } = snapshot().await else {
        panic!("missing public certificate")
    };
    let target = std::path::Path::new("export.pem");
    export_device_certificate(&backend.state, &pem, target).unwrap();
    assert!(fs::read(target).unwrap() == pem.as_ref());
    assert_eq!(
        export_device_certificate(&backend.state, &pem, target),
        Err(ExportError::Exists)
    );
    fs::remove_file(target).unwrap();
    let key = cert.key_pair.serialize_pem();
    for invalid in [
        key.clone(),
        format!("{}{key}", cert.cert.pem()),
        "broken".into(),
    ] {
        fs::write(&path, invalid).unwrap();
        assert!(matches!(snapshot().await, Certificate::Unavailable));
        assert_eq!(
            export_device_certificate(&backend.state, &pem, target),
            Err(ExportError::Changed)
        );
        assert!(!target.exists());
    }
    let other = rcgen::generate_simple_self_signed(vec!["other.invalid".into()]).unwrap();
    fs::write(&path, other.cert.pem()).unwrap();
    assert_eq!(
        export_device_certificate(&backend.state, &pem, target),
        Err(ExportError::Changed)
    );
    assert!(!target.exists());
    fs::remove_file(&path).unwrap();
    assert_eq!(
        export_device_certificate(&backend.state, &pem, target),
        Err(ExportError::Changed)
    );
    assert!(!target.exists());
    fs::write("sample.pem", &pem).unwrap();
    std::os::unix::fs::symlink(env::current_dir().unwrap().join("sample.pem"), &path).unwrap();
    assert!(matches!(snapshot().await, Certificate::Unavailable));
    assert_eq!(
        export_device_certificate(&backend.state, &pem, target),
        Err(ExportError::Changed)
    );
    assert!(!target.exists());
    fs::remove_file(&path).unwrap();
    fs::write(&path, &pem).unwrap();
    assert!(!proxy::ca::RootCa::default_key_path().exists());
    assert!(pem.starts_with(b"-----BEGIN CERTIFICATE-----"));
    assert!(!String::from_utf8_lossy(&pem).contains("PRIVATE KEY"));
    assert!(endpoint(None).await.is_none());
    assert!(
        endpoint(Some(std::net::Ipv4Addr::LOCALHOST))
            .await
            .is_none()
    );
    {
        let port = draft.http_port.unwrap();
        let expected = format!("http://192.0.2.10:{port}/cert");
        assert_eq!(endpoint(lan).await.as_deref(), Some(expected.as_str()));
        let download = || async {
            let mut client = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let request = format!(
                "GET /cert HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
            );
            client.write_all(request.as_bytes()).await.unwrap();
            let mut reply = Vec::new();
            client.read_to_end(&mut reply).await.unwrap();
            reply
        };
        let reply = download().await;
        assert!(reply.starts_with(b"HTTP/1.1 200") && reply.ends_with(&pem));
        fs::write(&path, &key).unwrap();
        let denied = download().await;
        assert!(denied.starts_with(b"HTTP/1.1 403"));
        assert!(!String::from_utf8_lossy(&denied).contains("PRIVATE KEY"));
        fs::write(&path, other.cert.pem()).unwrap();
        let rotated = download().await;
        assert!(rotated.starts_with(b"HTTP/1.1 200"));
        assert!(rotated.ends_with(other.cert.pem().as_bytes()) && !rotated.ends_with(&pem));
        draft.http_port = Some(second.local_addr().unwrap().port());
        *backend.state.settings.lock().await = draft.clone();
        assert_eq!(endpoint(lan).await.as_deref(), Some(expected.as_str()));
        backend.state.service.lock().await.disconnect().await;
        assert!(endpoint(lan).await.is_none());
        assert!(backend.state.traffic_store.lock().await.is_empty());
    }
    drop(second);
    backend
        .state
        .service
        .lock()
        .await
        .connect(&draft)
        .await
        .unwrap();
    assert_eq!(
        endpoint(lan).await,
        Some(format!(
            "http://192.0.2.10:{}/cert",
            draft.http_port.unwrap()
        ))
    );
    backend.state.service.lock().await.disconnect().await;
    assert!(endpoint(lan).await.is_none());
}
