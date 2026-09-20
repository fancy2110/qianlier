//! Out-of-band operational notices surfaced to the host application (the
//! Tauri frontend), distinct from captured traffic.
//!
//! The first consumer is MITM certificate-trust guidance: when a client aborts
//! the TLS handshake because it does not trust Qianlier's root CA, the proxy
//! emits [`ProxyNotice::ClientCertificateUntrusted`] so the UI can guide the
//! user to install the certificate instead of failing silently.

use serde::Serialize;

/// A non-traffic diagnostic event the proxy wants the user to know about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProxyNotice {
    /// A TLS client rejected the proxy's MITM certificate (root CA not trusted).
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
        classify_tls_error(error).map(|reason| Self::ClientCertificateUntrusted {
            host: host.into(),
            client: client.into(),
            reason: reason.to_string(),
        })
    }
}

/// Inspect a TLS error message for client-side trust rejection signals.
///
/// rustls surfaces the client's `unknown_ca` / `certificate_unknown` alerts as
/// strings containing e.g. `UnknownCA`, `certificate unknown`, or
/// `UnknownIssuer`. We match those conservatively and explicitly ignore
/// connection-level failures (reset / closed / timed out) that occur when an
/// app simply refuses the proxy without performing a handshake.
fn classify_tls_error(error: &(dyn std::fmt::Display + Send + Sync)) -> Option<&'static str> {
    let message = format!("{error}").to_lowercase();

    const RESET_MARKERS: &[&str] = &[
        "reset",
        "broken pipe",
        "connection closed",
        "unexpected eof",
        "timed out",
        "timeout",
        "not connected",
    ];
    if RESET_MARKERS.iter().any(|marker| message.contains(marker)) {
        return None;
    }

    const TRUST_MARKERS: &[(&str, &str)] = &[
        ("unknownca", "UnknownCA"),
        ("unknown ca", "UnknownCA"),
        ("unknown issuer", "UnknownIssuer"),
        ("unknownissuer", "UnknownIssuer"),
        ("certificate unknown", "CertificateUnknown"),
        ("certificate_unknown", "CertificateUnknown"),
        ("bad certificate", "BadCertificate"),
        ("badcertificate", "BadCertificate"),
        ("unknown certificate", "UnknownCertificate"),
        ("self signed", "SelfSignedCertificate"),
        ("self-signed", "SelfSignedCertificate"),
    ];
    TRUST_MARKERS
        .iter()
        .find(|(marker, _)| message.contains(marker))
        .map(|(_, reason)| *reason)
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
    }
}
