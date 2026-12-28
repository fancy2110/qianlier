//! Exercise the real policy and TLS handler using a private process HOME.
//! There is no gateway, system proxy operation or OS trust modification.
use super::{
    Service,
    proxy::tests::{assert_listeners, available_ports},
    system_proxy::SystemProxyManager,
};
use crate::{
    commands::ssl_proxying::update_host,
    model::traffic::TrafficStore,
    settings::{DaoSettings, NetworkMode},
    state::AppState,
};
use rustls::pki_types::{CertificateDer, pem::PemObject};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::broadcast,
};

#[tokio::test]
async fn ssl_host_restart_and_hot_edits_use_only_the_temporary_ca() {
    const CHILD: &str = "QIANLIER_SSL_TEST_DIR";
    let Some(home) = std::env::var_os(CHILD) else {
        let dir = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "service::ssl_test::ssl_host_restart_and_hot_edits_use_only_the_temporary_ca",
                "--nocapture",
            ])
            .env(CHILD, dir.path())
            .env("HOME", dir.path())
            .env("XDG_CONFIG_HOME", dir.path())
            .status()
            .unwrap();
        assert!(status.success() && dir.path().join("complete").exists());
        return;
    };
    let home = PathBuf::from(home);
    let path = proxy::ca::RootCa::default_cert_path();
    assert!(path.starts_with(&home) && !path.exists());
    assert!(DaoSettings::config_dir().starts_with(&home));
    let (http, https) = available_ports();
    let settings = DaoSettings {
        http_port: Some(http),
        https_port: Some(https),
        ssl_proxying_enabled: false,
        storage_enabled: false,
        ..Default::default()
    };
    let (tx, _keep) = broadcast::channel(16);
    let (status, _) = broadcast::channel(4);
    let service = Service::new(NetworkMode::Proxy, tx.clone(), status);
    let state = AppState::new(
        TrafficStore::new_in(&home, false, false),
        service,
        settings.clone(),
        tx,
        SystemProxyManager::new(),
    );
    let host = "localhost:443";
    state.service.lock().await.connect(&settings).await.unwrap();
    assert_listeners([http, https], true);
    let result = update_host(host.into(), true, &state).await.unwrap();
    assert!(result.running && result.restart_required && !result.decrypting);
    let result = update_host(host.into(), false, &state).await.unwrap();
    assert!(result.running && !result.restart_required && !result.decrypting);
    assert!(!path.exists());
    state.service.lock().await.disconnect().await;
    assert_listeners([http, https], false);
    let result = update_host(host.into(), true, &state).await.unwrap();
    assert!(!result.running && !result.decrypting && !result.restart_required);
    let saved = DaoSettings::load_from_file();
    assert_eq!(saved.ssl_proxying_hosts, ["localhost"]);
    // Aliases normalize to the same exact host and never duplicate the entry.
    for alias in ["LOCALHOST:443", "localhost.", "LocalHost", "[::1]:443"] {
        let result = update_host(alias.into(), true, &state).await.unwrap();
        assert!(!result.running && !result.decrypting && !result.restart_required);
        let saved = DaoSettings::load_from_file();
        let expected: &[&str] = if alias.starts_with('[') {
            &["localhost", "::1"]
        } else {
            &["localhost"]
        };
        assert_eq!(saved.ssl_proxying_hosts, expected, "{alias}");
    }
    let result = update_host("LOCALHOST:443".into(), false, &state)
        .await
        .unwrap();
    assert!(!result.running && !result.decrypting && !result.restart_required);
    assert_eq!(DaoSettings::load_from_file().ssl_proxying_hosts, ["::1"]);
    let result = update_host("[::1]".into(), false, &state).await.unwrap();
    assert!(!result.running && !result.decrypting && !result.restart_required);
    let result = update_host("LocalHost.".into(), true, &state)
        .await
        .unwrap();
    assert!(!result.running && !result.decrypting && !result.restart_required);
    assert_eq!(
        DaoSettings::load_from_file().ssl_proxying_hosts,
        ["localhost"]
    );
    assert!(!path.exists());
    state.service.lock().await.connect(&saved).await.unwrap();
    assert_listeners([http, https], true);
    let pem = proxy::ca::read_public_cert(&path).unwrap();
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(&pem).unwrap())
        .unwrap();
    let tls = tokio_rustls::TlsConnector::from(Arc::new(
        rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    ));
    let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("localhost:{}", origin.local_addr().unwrap().port());
    let connect = || async {
        let mut client = TcpStream::connect(("127.0.0.1", http)).await.unwrap();
        client
            .write_all(format!("CONNECT {addr} HTTP/1.1\r\nHost: {addr}\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut response = Vec::new();
        while !response.ends_with(b"\r\n\r\n") {
            response.push(client.read_u8().await.unwrap());
            assert!(response.len() < 8192);
        }
        assert!(response.starts_with(b"HTTP/1.1 200"));
        client
    };
    tokio::time::timeout(Duration::from_secs(8), async {
        let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
        let stream = tls.connect(name.clone(), connect().await).await.unwrap();
        drop(stream);
        let result = update_host(host.into(), false, &state).await.unwrap();
        assert!(!result.decrypting && !result.restart_required);
        let mut client = connect().await;
        client.write_all(b"passthrough").await.unwrap();
        let (mut upstream, _) = origin.accept().await.unwrap();
        let mut relayed = [0; 11];
        upstream.read_exact(&mut relayed).await.unwrap();
        assert_eq!(&relayed, b"passthrough");
        let result = update_host(host.into(), true, &state).await.unwrap();
        assert!(result.decrypting && !result.restart_required);
        let stream = tls.connect(name, connect().await).await.unwrap();
        drop(stream);
    })
    .await
    .unwrap();
    state.service.lock().await.disconnect().await;
    assert_listeners([http, https], false);
    std::fs::write(home.join("complete"), []).unwrap();
}
