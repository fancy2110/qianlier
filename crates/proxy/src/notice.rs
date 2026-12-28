//! TLS diagnostics are independent of traffic records. A client alert
//! indicates rejection but does not identify the client's trust policy.

use serde::Serialize;

/// A non-traffic diagnostic event the proxy wants the user to know about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProxyNotice {
    /// A TLS client rejected the proxy's MITM certificate.
    ClientCertificateUntrusted {
        /// Target host the client tried to reach through CONNECT.
        host: String,
        /// Peer address of the client that aborted the handshake.
        client: String,
        /// Short, human-readable classification of the TLS failure.
        reason: String,
    },
}

impl ProxyNotice {
    /// Classify a TLS acceptor error. Returns a certificate-trust notice when
    /// the failure looks like the client rejecting our CA, and `None` for
    /// benign disconnects (reset, closed, timeout) that must not alarm the user.
    pub fn client_cert_untrusted(
        host: impl Into<String>,
        client: impl Into<String>,
        error: &(dyn std::fmt::Display + Send + Sync),
    ) -> Option<Self> {
        let reason = classify_tls_failure(error);
        reason
            .is_certificate_rejection()
            .then(|| Self::ClientCertificateUntrusted {
                host: host.into(),
                client: client.into(),
                reason: reason.as_str().to_string(),
            })
    }
}

/// Bounded, stable classification of a client TLS handshake failure. Used both
/// for the user notice (certificate rejections only) and the diagnostic
/// `X-Qianlier-Tls-Reason` response header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsFailureReason {
    UnknownCa,
    UnknownIssuer,
    CertificateUnknown,
    BadCertificate,
    UnknownCertificate,
    SelfSignedCertificate,
    CertificateExpired,
    CertificateRevoked,
    UnsupportedCertificate,
    NoApplicationProtocol,
    PeerReset,
    UnexpectedEof,
    Timeout,
    Other,
}

impl TlsFailureReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnknownCa => "UnknownCA",
            Self::UnknownIssuer => "UnknownIssuer",
            Self::CertificateUnknown => "CertificateUnknown",
            Self::BadCertificate => "BadCertificate",
            Self::UnknownCertificate => "UnknownCertificate",
            Self::SelfSignedCertificate => "SelfSignedCertificate",
            Self::CertificateExpired => "CertificateExpired",
            Self::CertificateRevoked => "CertificateRevoked",
            Self::UnsupportedCertificate => "UnsupportedCertificate",
            Self::NoApplicationProtocol => "NoApplicationProtocol",
            Self::PeerReset => "PeerReset",
            Self::UnexpectedEof => "UnexpectedEof",
            Self::Timeout => "Timeout",
            Self::Other => "Other",
        }
    }

    /// True when the error reports the client rejecting the proxy certificate.
    /// Connection resets, EOF, timeouts, ALPN mismatch and malformed input are
    /// traffic diagnostics, not certificate-trust notices.
    pub fn is_certificate_rejection(self) -> bool {
        matches!(
            self,
            Self::UnknownCa
                | Self::UnknownIssuer
                | Self::CertificateUnknown
                | Self::BadCertificate
                | Self::UnknownCertificate
                | Self::SelfSignedCertificate
                | Self::CertificateExpired
                | Self::CertificateRevoked
                | Self::UnsupportedCertificate
        )
    }
}

/// Classify a TLS error into a bounded reason enum. The raw error string is
/// never exposed as a new diagnostic value; only the enum name is.
pub fn classify_tls_failure(error: &(dyn std::fmt::Display + Send + Sync)) -> TlsFailureReason {
    let message = format!("{error}").to_lowercase();

    // Connection-level failures happen when an app simply refuses the proxy
    // without completing a handshake; never report them as trust rejection.
    const TIMEOUT_MARKERS: &[&str] = &["timed out", "timeout"];
    if TIMEOUT_MARKERS
        .iter()
        .any(|marker| message.contains(marker))
    {
        return TlsFailureReason::Timeout;
    }
    const EOF_MARKERS: &[&str] = &[
        "unexpected eof",
        "unexpectedeof",
        "unexpected end of file",
        "close_notify",
        "closed without sending",
        "connection closed",
        "eof",
    ];
    if EOF_MARKERS.iter().any(|marker| message.contains(marker)) {
        return TlsFailureReason::UnexpectedEof;
    }
    const RESET_MARKERS: &[&str] = &[
        "reset",
        "broken pipe",
        "not connected",
        "connection aborted",
    ];
    if RESET_MARKERS.iter().any(|marker| message.contains(marker)) {
        return TlsFailureReason::PeerReset;
    }

    // ALPN mismatch: the client offered protocols the MITM server does not
    // speak. This is a protocol negotiation failure, not a certificate issue.
    const ALPN_MARKERS: &[&str] = &[
        "noapplicationprotocol",
        "no application protocol",
        "doesn't support any known protocol",
        "does not support any known protocol",
        "no known protocol",
    ];
    if ALPN_MARKERS.iter().any(|marker| message.contains(marker)) {
        return TlsFailureReason::NoApplicationProtocol;
    }

    const TRUST_MARKERS: &[(&str, TlsFailureReason)] = &[
        ("unknownca", TlsFailureReason::UnknownCa),
        ("unknown ca", TlsFailureReason::UnknownCa),
        ("unknown issuer", TlsFailureReason::UnknownIssuer),
        ("unknownissuer", TlsFailureReason::UnknownIssuer),
        ("certificateunknown", TlsFailureReason::CertificateUnknown),
        ("certificate unknown", TlsFailureReason::CertificateUnknown),
        ("certificate_unknown", TlsFailureReason::CertificateUnknown),
        ("bad certificate", TlsFailureReason::BadCertificate),
        ("badcertificate", TlsFailureReason::BadCertificate),
        ("unknown certificate", TlsFailureReason::UnknownCertificate),
        ("self signed", TlsFailureReason::SelfSignedCertificate),
        ("self-signed", TlsFailureReason::SelfSignedCertificate),
        ("certificateexpired", TlsFailureReason::CertificateExpired),
        ("certificate expired", TlsFailureReason::CertificateExpired),
        ("certificaterevoked", TlsFailureReason::CertificateRevoked),
        ("certificate revoked", TlsFailureReason::CertificateRevoked),
        (
            "unsupportedcertificate",
            TlsFailureReason::UnsupportedCertificate,
        ),
        (
            "unsupported certificate",
            TlsFailureReason::UnsupportedCertificate,
        ),
    ];
    TRUST_MARKERS
        .iter()
        .find(|(marker, _)| message.contains(marker))
        .map(|(_, reason)| *reason)
        .unwrap_or(TlsFailureReason::Other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice_for(message: &str) -> Option<ProxyNotice> {
        ProxyNotice::client_cert_untrusted(
            "example.com",
            "127.0.0.1:5",
            &std::io::Error::new(std::io::ErrorKind::Other, message),
        )
    }

    #[test]
    fn detects_unknown_ca_alert() {
        assert!(
            notice_for("tls connection init failed: received fatal alert: UnknownCA").is_some()
        );
        assert!(notice_for("invalid peer certificate: UnknownIssuer").is_some());
        assert!(notice_for("peer sent fatal alert: certificate unknown").is_some());
    }

    #[test]
    fn ignores_benign_disconnects() {
        assert!(notice_for("connection reset by peer").is_none());
        assert!(notice_for("unexpected EOF during handshake").is_none());
        assert!(notice_for("operation timed out").is_none());
        assert!(notice_for("peer closed connection without sending TLS close_notify").is_none());
        assert!(notice_for("unexpected end of file").is_none());
    }

    #[test]
    fn classifies_real_rustls_alert_display_strings() {
        use rustls::AlertDescription;
        let cases = [
            (AlertDescription::UnknownCA, TlsFailureReason::UnknownCa),
            (
                AlertDescription::BadCertificate,
                TlsFailureReason::BadCertificate,
            ),
            (
                AlertDescription::CertificateUnknown,
                TlsFailureReason::CertificateUnknown,
            ),
            (
                AlertDescription::CertificateExpired,
                TlsFailureReason::CertificateExpired,
            ),
            (
                AlertDescription::CertificateRevoked,
                TlsFailureReason::CertificateRevoked,
            ),
            (
                AlertDescription::UnsupportedCertificate,
                TlsFailureReason::UnsupportedCertificate,
            ),
            (
                AlertDescription::NoApplicationProtocol,
                TlsFailureReason::NoApplicationProtocol,
            ),
        ];
        for (alert, expected) in cases {
            let error = rustls::Error::AlertReceived(alert);
            assert_eq!(classify_tls_failure(&error), expected, "alert {alert:?}");
            let notice = ProxyNotice::client_cert_untrusted("example.com", "127.0.0.1:5", &error);
            if expected.is_certificate_rejection() {
                assert!(notice.is_some(), "alert {alert:?} should notify");
            } else {
                assert!(notice.is_none(), "alert {alert:?} must not notify");
            }
        }
        assert_eq!(
            classify_tls_failure(&rustls::Error::NoApplicationProtocol),
            TlsFailureReason::NoApplicationProtocol
        );
        assert_eq!(
            classify_tls_failure(&std::io::Error::from(std::io::ErrorKind::TimedOut)),
            TlsFailureReason::Timeout
        );
    }

    mod real_handshakes {
        use super::*;
        use rustls::client::danger::{
            HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
        };
        use rustls::pki_types::{
            CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime,
        };
        use rustls::{DigitallySignedStruct, SignatureScheme};
        use std::sync::Arc;
        use tokio::io::AsyncWriteExt;
        use tokio_rustls::{TlsAcceptor, TlsConnector};

        fn server_config_and_cert() -> (Arc<rustls::ServerConfig>, CertificateDer<'static>) {
            crate::ensure_crypto_provider();
            let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
            let mut params = rcgen::CertificateParams::new(vec!["localhost".to_string()]).unwrap();
            params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
            params.key_usages = vec![rcgen::KeyUsagePurpose::DigitalSignature];
            let cert = params.self_signed(&key).unwrap();
            let cert_der = CertificateDer::from(cert.der().to_vec());
            let provider = rustls::crypto::CryptoProvider::get_default()
                .unwrap()
                .clone();
            let mut config = rustls::ServerConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert_der.clone()],
                    PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
                )
                .unwrap();
            config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
            (Arc::new(config), cert_der)
        }

        fn server_config() -> Arc<rustls::ServerConfig> {
            server_config_and_cert().0
        }

        fn client_config_with_verifier(
            verifier: Arc<dyn ServerCertVerifier>,
        ) -> rustls::ClientConfig {
            crate::ensure_crypto_provider();
            let provider = rustls::crypto::CryptoProvider::get_default()
                .unwrap()
                .clone();
            rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .dangerous()
                .with_custom_certificate_verifier(verifier)
                .with_no_client_auth()
        }

        fn empty_root_client_config() -> rustls::ClientConfig {
            crate::ensure_crypto_provider();
            let provider = rustls::crypto::CryptoProvider::get_default()
                .unwrap()
                .clone();
            rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(rustls::RootCertStore::empty())
                .with_no_client_auth()
        }

        fn trusting_client_config(cert_der: CertificateDer<'static>) -> rustls::ClientConfig {
            crate::ensure_crypto_provider();
            let provider = rustls::crypto::CryptoProvider::get_default()
                .unwrap()
                .clone();
            let mut roots = rustls::RootCertStore::empty();
            roots.add(cert_der).unwrap();
            rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(roots)
                .with_no_client_auth()
        }

        #[derive(Debug)]
        struct RejectWith(rustls::CertificateError);

        impl ServerCertVerifier for RejectWith {
            fn verify_server_cert(
                &self,
                _end_entity: &CertificateDer<'_>,
                _intermediates: &[CertificateDer<'_>],
                _server_name: &ServerName<'_>,
                _ocsp_response: &[u8],
                _now: UnixTime,
            ) -> Result<ServerCertVerified, rustls::Error> {
                Err(rustls::Error::InvalidCertificate(self.0.clone()))
            }

            fn verify_tls12_signature(
                &self,
                _message: &[u8],
                _cert: &CertificateDer<'_>,
                _dss: &DigitallySignedStruct,
            ) -> Result<HandshakeSignatureValid, rustls::Error> {
                Err(rustls::Error::General("unreachable".into()))
            }

            fn verify_tls13_signature(
                &self,
                _message: &[u8],
                _cert: &CertificateDer<'_>,
                _dss: &DigitallySignedStruct,
            ) -> Result<HandshakeSignatureValid, rustls::Error> {
                Err(rustls::Error::General("unreachable".into()))
            }

            fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
                vec![SignatureScheme::ECDSA_NISTP256_SHA256]
            }
        }

        /// Runs a real server accept against a real client and returns the
        /// acceptor's error, which is what tunnel.rs passes to the classifier.
        async fn accept_error(
            server_config: Arc<rustls::ServerConfig>,
            client_config: rustls::ClientConfig,
        ) -> std::io::Error {
            let (client_io, server_io) = tokio::io::duplex(64 * 1024);
            let acceptor = TlsAcceptor::from(server_config);
            let server = tokio::spawn(async move { acceptor.accept(server_io).await.map(|_| ()) });
            let connector = TlsConnector::from(Arc::new(client_config));
            let name = ServerName::try_from("localhost").unwrap();
            let _client_result = connector.connect(name, client_io).await;
            server.await.unwrap().expect_err("server accept must fail")
        }

        #[tokio::test]
        async fn empty_root_client_alert_classifies_as_unknown_ca() {
            let error = accept_error(server_config(), empty_root_client_config()).await;
            assert_eq!(
                classify_tls_failure(&error),
                TlsFailureReason::UnknownCa,
                "server saw: {error}"
            );
            assert!(
                ProxyNotice::client_cert_untrusted("localhost", "127.0.0.1:5", &error).is_some()
            );
        }

        #[tokio::test]
        async fn bad_certificate_alert_classifies_as_bad_certificate() {
            let config = client_config_with_verifier(Arc::new(RejectWith(
                rustls::CertificateError::BadEncoding,
            )));
            let error = accept_error(server_config(), config).await;
            assert_eq!(
                classify_tls_failure(&error),
                TlsFailureReason::BadCertificate,
                "server saw: {error}"
            );
            let notice = ProxyNotice::client_cert_untrusted("localhost", "127.0.0.1:5", &error)
                .expect("bad certificate alert should notify");
            match notice {
                ProxyNotice::ClientCertificateUntrusted { reason, .. } => {
                    assert_eq!(reason, "BadCertificate");
                }
            }
        }

        #[tokio::test]
        async fn certificate_unknown_alert_classifies_as_certificate_unknown() {
            let config = client_config_with_verifier(Arc::new(RejectWith(
                rustls::CertificateError::Other(rustls::OtherError(Arc::new(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "custom rejection",
                )))),
            )));
            let error = accept_error(server_config(), config).await;
            assert_eq!(
                classify_tls_failure(&error),
                TlsFailureReason::CertificateUnknown,
                "server saw: {error}"
            );
        }

        #[tokio::test]
        async fn alpn_mismatch_is_not_a_certificate_notice() {
            let (server, cert_der) = server_config_and_cert();
            let mut config = trusting_client_config(cert_der);
            config.alpn_protocols = vec![b"h3".to_vec()];
            let error = accept_error(server, config).await;
            assert_eq!(
                classify_tls_failure(&error),
                TlsFailureReason::NoApplicationProtocol,
                "server saw: {error}"
            );
            assert!(
                ProxyNotice::client_cert_untrusted("localhost", "127.0.0.1:5", &error).is_none(),
                "ALPN mismatch must not be reported as certificate rejection"
            );
        }

        #[tokio::test]
        async fn abrupt_disconnect_is_not_a_certificate_notice() {
            let (mut client_io, server_io) = tokio::io::duplex(64 * 1024);
            let acceptor = TlsAcceptor::from(server_config());
            let server = tokio::spawn(async move { acceptor.accept(server_io).await.map(|_| ()) });
            // Send non-TLS bytes then close, like an app that aborts the tunnel.
            let _ = client_io
                .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
                .await;
            drop(client_io);
            let error = server
                .await
                .unwrap()
                .expect_err("plaintext must not accept");
            let reason = classify_tls_failure(&error);
            assert!(
                !reason.is_certificate_rejection(),
                "abrupt disconnect classified as {reason:?}: {error}"
            );
            assert!(
                ProxyNotice::client_cert_untrusted("localhost", "127.0.0.1:5", &error).is_none()
            );

            // EOF without any bytes.
            let (client_io, server_io) = tokio::io::duplex(64 * 1024);
            let acceptor = TlsAcceptor::from(server_config());
            let server = tokio::spawn(async move { acceptor.accept(server_io).await.map(|_| ()) });
            drop(client_io);
            let error = server.await.unwrap().expect_err("EOF must not accept");
            let reason = classify_tls_failure(&error);
            assert!(
                !reason.is_certificate_rejection(),
                "EOF classified as {reason:?}: {error}"
            );
            assert!(
                ProxyNotice::client_cert_untrusted("localhost", "127.0.0.1:5", &error).is_none()
            );
        }
    }

    #[test]
    fn classifies_real_rustls_client_alerts() {
        for (alert, expected) in [
            (rustls::AlertDescription::UnknownCA, "UnknownCA"),
            (
                rustls::AlertDescription::CertificateUnknown,
                "CertificateUnknown",
            ),
            (rustls::AlertDescription::BadCertificate, "BadCertificate"),
        ] {
            let error = rustls::Error::AlertReceived(alert);
            let wrapped = std::io::Error::new(std::io::ErrorKind::InvalidData, error.clone());
            for source in [&error as &(dyn std::fmt::Display + Send + Sync), &wrapped] {
                let notice =
                    ProxyNotice::client_cert_untrusted("example.com", "127.0.0.1:50001", source)
                        .expect("real rustls alert must be classified");
                match notice {
                    ProxyNotice::ClientCertificateUntrusted { reason, .. } => {
                        assert_eq!(reason, expected, "{source}");
                    }
                }
            }
        }
    }

    #[test]
    fn ignores_io_reset_eof_and_timeout_errors() {
        for error in [
            std::io::Error::from(std::io::ErrorKind::ConnectionReset),
            std::io::Error::from(std::io::ErrorKind::UnexpectedEof),
            std::io::Error::from(std::io::ErrorKind::TimedOut),
            std::io::Error::from(std::io::ErrorKind::BrokenPipe),
            std::io::Error::from(std::io::ErrorKind::ConnectionAborted),
        ] {
            assert!(
                ProxyNotice::client_cert_untrusted("example.com", "127.0.0.1:50001", &error)
                    .is_none(),
                "benign error must not alert: {error}"
            );
        }
        let tunnel_timeout: std::io::Error = std::io::ErrorKind::TimedOut.into();
        assert!(
            ProxyNotice::client_cert_untrusted("example.com", "127.0.0.1:50001", &tunnel_timeout)
                .is_none()
        );
    }
}
