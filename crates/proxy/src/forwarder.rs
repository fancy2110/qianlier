use crate::body::{RequestBody, ResponseBody};
use crate::config::ProxyConfig;
use crate::error::{ProxyError, ProxyResult};
use crate::executor::LocalExecutor;
use crate::timing::connector::{Observe, Resolver, Tcp};
use async_trait::async_trait;
use http::{Request, Response, Version};
use hyper::body::{Body, Incoming};
use hyper_util::client::legacy::{Client, connect::HttpConnector};
use std::sync::Arc;
use tracing::warn;

#[async_trait]
pub trait ForwardRequest<B1, B2> {
    type Error;
    async fn request(&self, req: Request<B1>) -> Result<Response<B2>, Self::Error>;
}

pub struct Forwarder<C, B> {
    inner: Client<C, B>,
    inner_h2: Client<C, B>,
}

#[async_trait]
impl<C, B1> ForwardRequest<B1, ResponseBody> for Forwarder<C, B1>
where
    C: Send + Sync + hyper_util::client::legacy::connect::Connect + Clone + 'static,
    B1: Body + Send + Sync + Unpin + 'static,
    <B1 as Body>::Data: Send,
    <B1 as Body>::Error: Into<Box<dyn std::error::Error + Send + Sync + 'static>>,
{
    type Error = ProxyError;

    async fn request(&self, req: Request<B1>) -> Result<Response<ResponseBody>, Self::Error> {
        let response = self.request_directly(req).await?;
        Ok(response.map(ResponseBody::Incoming))
    }
}

impl<C, B1> Forwarder<C, B1>
where
    C: Send + Sync + hyper_util::client::legacy::connect::Connect + Clone + 'static,
    B1: Body + Send + Unpin + 'static,
    <B1 as Body>::Data: Send,
    <B1 as Body>::Error: Into<Box<dyn std::error::Error + Send + Sync + 'static>>,
{
    async fn request_directly(&self, req: Request<B1>) -> ProxyResult<Response<Incoming>> {
        let version = req.version();
        let host = req.uri().host().unwrap_or("").to_string();
        let result = match version {
            // A decrypted HTTP/2 client request does not imply the origin
            // speaks HTTP/2. For TLS upstreams let ALPN choose the protocol:
            // h2-capable origins still negotiate h2 on `inner`, while
            // HTTP/1.1-only origins receive a valid HTTP/1.1 request instead
            // of a forced-h2 handshake failure. Plain `http://` requests keep
            // using the h2c client for upstreams that only accept HTTP/2.
            Version::HTTP_2 if req.uri().scheme_str() == Some("https") => {
                let mut req = req;
                *req.version_mut() = Version::HTTP_11;
                self.inner.request(req).await
            }
            Version::HTTP_2 => self.inner_h2.request(req).await,
            _ => self.inner.request(req).await,
        };
        result.map_err(|e| {
            warn!(
                target: "qianlier_proxy",
                %host,
                ?version,
                error = %e,
                "proxy.upstream.fetch_failed"
            );
            ProxyError::FailedToFetchFromUpstream(e.to_string())
        })
    }
}

impl<B> Forwarder<Observe<Tcp>, B>
where
    B: Body + Send + Unpin + 'static,
    <B as Body>::Data: Send,
    <B as Body>::Error: Into<Box<dyn std::error::Error + Send + Sync + 'static>>,
{
    pub async fn try_new_http_only(config: &Arc<ProxyConfig>) -> ProxyResult<Self> {
        warn!(
            target: "qianlier_proxy",
            "Request forwarder is working without TLS support! \
             This mode is intended for testing only."
        );

        let executor = LocalExecutor::current();
        let mut http = HttpConnector::new_with_resolver(Resolver);
        http.enforce_http(true);
        http.set_reuse_address(true);
        http.set_keepalive(Some(config.upstream_idle_timeout));

        let inner = Client::builder(executor.clone()).build::<_, B>(Observe(Tcp(http.clone())));
        let inner_h2 = Client::builder(executor)
            .http2_only(true)
            .build::<_, B>(Observe(Tcp(http)));

        Ok(Self { inner, inner_h2 })
    }
}

#[cfg(feature = "rustls-backend")]
impl<B1> Forwarder<Observe<hyper_rustls::HttpsConnector<Tcp>>, B1>
where
    B1: Body + Send + Unpin + 'static,
    <B1 as Body>::Data: Send,
    <B1 as Body>::Error: Into<Box<dyn std::error::Error + Send + Sync + 'static>>,
{
    pub async fn try_new(config: &Arc<ProxyConfig>) -> ProxyResult<Self> {
        tracing::info!(target: "qianlier_proxy", "Rustls backend: Platform verifier used for backend connections");

        let executor = LocalExecutor::current();

        let builder = hyper_rustls::HttpsConnectorBuilder::new().with_platform_verifier();
        let builder_h2 = hyper_rustls::HttpsConnectorBuilder::new().with_platform_verifier();

        let mut http = HttpConnector::new_with_resolver(Resolver);
        http.enforce_http(false);
        http.set_reuse_address(true);
        http.set_keepalive(Some(config.upstream_idle_timeout));

        let connector = builder
            .https_or_http()
            .enable_all_versions()
            .wrap_connector(Tcp(http.clone()));

        let connector_h2 = builder_h2
            .https_or_http()
            .enable_http2()
            .wrap_connector(Tcp(http));

        let inner = Client::builder(executor.clone()).build::<_, B1>(Observe(connector));
        let inner_h2 = Client::builder(executor)
            .http2_only(true)
            .build::<_, B1>(Observe(connector_h2));

        Ok(Self { inner, inner_h2 })
    }
}

#[cfg(all(feature = "native-tls-backend", not(feature = "rustls-backend")))]
impl<B1> Forwarder<Observe<hyper_tls::HttpsConnector<Tcp>>, B1>
where
    B1: Body + Send + Unpin + 'static,
    <B1 as Body>::Data: Send,
    <B1 as Body>::Error: Into<Box<dyn std::error::Error + Send + Sync + 'static>>,
{
    pub async fn try_new(config: &Arc<ProxyConfig>) -> ProxyResult<Self> {
        tracing::info!(target: "qianlier_proxy", "Native TLS support enabled for backend connections (native-tls)");

        let executor = LocalExecutor::current();

        let try_build_connector = |alpns: &[&str]| {
            hyper_tls::native_tls::TlsConnector::builder()
                .request_alpns(alpns)
                .build()
                .map_err(|e| ProxyError::FailedToBuildForwarder(e.to_string()))
                .map(|tls| {
                    let mut http = HttpConnector::new_with_resolver(Resolver);
                    http.enforce_http(false);
                    http.set_reuse_address(true);
                    http.set_keepalive(Some(config.upstream_idle_timeout));
                    hyper_tls::HttpsConnector::from((Tcp(http), tls.into()))
                })
        };

        let connector = try_build_connector(&["h2", "http/1.1"])?;
        let inner = Client::builder(executor.clone()).build::<_, B1>(Observe(connector));

        let connector_h2 = try_build_connector(&["h2"])?;
        let inner_h2 = Client::builder(executor)
            .http2_only(true)
            .build::<_, B1>(Observe(connector_h2));

        Ok(Self { inner, inner_h2 })
    }
}

#[cfg(feature = "rustls-backend")]
pub type HttpsForwarder = Forwarder<Observe<hyper_rustls::HttpsConnector<Tcp>>, RequestBody>;

#[cfg(all(feature = "native-tls-backend", not(feature = "rustls-backend")))]
pub type HttpsForwarder = Forwarder<Observe<hyper_tls::HttpsConnector<Tcp>>, RequestBody>;

#[cfg(not(any(feature = "rustls-backend", feature = "native-tls-backend")))]
pub type HttpsForwarder = Forwarder<Observe<Tcp>, RequestBody>;

pub async fn create_forwarder(config: &Arc<ProxyConfig>) -> ProxyResult<HttpsForwarder> {
    #[cfg(feature = "rustls-backend")]
    {
        HttpsForwarder::try_new(config).await
    }

    #[cfg(all(feature = "native-tls-backend", not(feature = "rustls-backend")))]
    {
        HttpsForwarder::try_new(config).await
    }

    #[cfg(not(any(feature = "rustls-backend", feature = "native-tls-backend")))]
    {
        HttpsForwarder::try_new_http_only(config).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_forwarder_creation() {
        let config = Arc::new(ProxyConfig::default());
        let forwarder = create_forwarder(&config).await;
        assert!(forwarder.is_ok());
    }

    #[cfg(feature = "rustls-backend")]
    mod tls_alpn {
        use super::*;
        use bytes::Bytes;
        use http_body_util::{BodyExt, Full};
        use hyper::service::service_fn;
        use hyper_util::rt::TokioExecutor;
        use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
        use std::net::SocketAddr;
        use tokio::net::TcpListener;
        use tokio::sync::mpsc;
        use tokio_rustls::TlsAcceptor;

        type TestForwarder = Forwarder<Observe<hyper_rustls::HttpsConnector<Tcp>>, RequestBody>;

        fn test_tls_material() -> (
            CertificateDer<'static>,
            CertificateDer<'static>,
            PrivateKeyDer<'static>,
        ) {
            let ca_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
                .expect("generate test CA key");
            let mut ca_params = rcgen::CertificateParams::default();
            ca_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
            ca_params
                .distinguished_name
                .push(rcgen::DnType::CommonName, "Forwarder Test CA");
            ca_params.key_usages = vec![
                rcgen::KeyUsagePurpose::KeyCertSign,
                rcgen::KeyUsagePurpose::DigitalSignature,
            ];
            let ca_cert = ca_params.self_signed(&ca_key).expect("self-sign test CA");

            let leaf_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
                .expect("generate test leaf key");
            let mut leaf_params =
                rcgen::CertificateParams::new(vec!["localhost".to_string()]).expect("leaf params");
            leaf_params
                .distinguished_name
                .push(rcgen::DnType::CommonName, "localhost");
            let leaf_cert = leaf_params
                .signed_by(&leaf_key, &ca_cert, &ca_key)
                .expect("sign test leaf");

            (
                ca_cert.der().clone(),
                leaf_cert.der().clone(),
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der())),
            )
        }

        fn client_config(ca_der: CertificateDer<'static>) -> rustls::ClientConfig {
            let provider = rustls::crypto::CryptoProvider::get_default()
                .expect("crypto provider installed")
                .clone();
            let mut roots = rustls::RootCertStore::empty();
            roots.add(ca_der).expect("trust test CA");
            rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("safe protocol versions")
                .with_root_certificates(roots)
                .with_no_client_auth()
        }

        fn forwarder_with_config(config: rustls::ClientConfig) -> TestForwarder {
            let executor = LocalExecutor::current();
            let mut http = HttpConnector::new_with_resolver(Resolver);
            http.enforce_http(false);
            http.set_reuse_address(true);

            let connector = hyper_rustls::HttpsConnectorBuilder::new()
                .with_tls_config(config.clone())
                .https_or_http()
                .enable_all_versions()
                .wrap_connector(Tcp(http.clone()));
            let connector_h2 = hyper_rustls::HttpsConnectorBuilder::new()
                .with_tls_config(config)
                .https_or_http()
                .enable_http2()
                .wrap_connector(Tcp(http));

            let inner =
                Client::builder(executor.clone()).build::<_, RequestBody>(Observe(connector));
            let inner_h2 = Client::builder(executor)
                .http2_only(true)
                .build::<_, RequestBody>(Observe(connector_h2));
            Forwarder { inner, inner_h2 }
        }

        fn forwarder_trusting(ca_der: CertificateDer<'static>) -> TestForwarder {
            forwarder_with_config(client_config(ca_der))
        }

        /// TLS origin on loopback advertising exactly `alpn`; reports the HTTP
        /// version of each request it receives.
        async fn spawn_tls_origin(
            alpn: &[&str],
            leaf_der: CertificateDer<'static>,
            key_der: PrivateKeyDer<'static>,
        ) -> (SocketAddr, mpsc::Receiver<http::Version>) {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind origin");
            let addr = listener.local_addr().expect("origin addr");
            let provider = rustls::crypto::CryptoProvider::get_default()
                .expect("crypto provider installed")
                .clone();
            let mut server_config = rustls::ServerConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("server versions")
                .with_no_client_auth()
                .with_single_cert(vec![leaf_der], key_der)
                .expect("server cert");
            server_config.alpn_protocols = alpn.iter().map(|p| p.as_bytes().to_vec()).collect();
            let acceptor = TlsAcceptor::from(Arc::new(server_config));
            let serve_h2 = alpn.contains(&"h2");
            let (tx, rx) = mpsc::channel(4);
            tokio::spawn(async move {
                loop {
                    let Ok((stream, _)) = listener.accept().await else {
                        break;
                    };
                    let acceptor = acceptor.clone();
                    let tx = tx.clone();
                    tokio::spawn(async move {
                        let Ok(tls) = acceptor.accept(stream).await else {
                            return;
                        };
                        let service = service_fn(move |req: Request<Incoming>| {
                            let _ = tx.try_send(req.version());
                            async {
                                Ok::<_, std::convert::Infallible>(Response::new(Full::new(
                                    Bytes::from_static(b"ok"),
                                )))
                            }
                        });
                        let io = hyper_util::rt::TokioIo::new(tls);
                        if serve_h2 {
                            let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                                .serve_connection(io, service)
                                .await;
                        } else {
                            let _ = hyper::server::conn::http1::Builder::new()
                                .serve_connection(io, service)
                                .await;
                        }
                    });
                }
            });
            (addr, rx)
        }

        async fn get_h2_result(
            forwarder: &TestForwarder,
            port: u16,
        ) -> Result<Response<Incoming>, ProxyError> {
            let req = Request::builder()
                .method("GET")
                .uri(format!("https://localhost:{port}/"))
                .version(Version::HTTP_2)
                .body(RequestBody::empty())
                .expect("build request");
            forwarder.request_directly(req).await
        }

        async fn get_h2(forwarder: &TestForwarder, port: u16) -> Response<Incoming> {
            get_h2_result(forwarder, port)
                .await
                .expect("h2 client request to TLS origin should succeed")
        }

        #[tokio::test]
        async fn h2_client_request_to_http1_only_tls_origin_uses_http1() {
            crate::ensure_crypto_provider();
            let (ca_der, leaf_der, key_der) = test_tls_material();
            // No ALPN: like origins that only speak HTTP/1.1 (e.g. www.baidu.com).
            let (addr, mut received) = spawn_tls_origin(&[], leaf_der, key_der).await;
            let forwarder = forwarder_trusting(ca_der);

            let response = get_h2(&forwarder, addr.port()).await;
            assert_eq!(response.status(), http::StatusCode::OK);
            let body = response
                .into_body()
                .collect()
                .await
                .expect("collect body")
                .to_bytes();
            assert_eq!(body, "ok");
            assert_eq!(received.recv().await, Some(Version::HTTP_11));
        }

        #[tokio::test]
        async fn h2_client_request_to_h2_tls_origin_still_negotiates_h2() {
            crate::ensure_crypto_provider();
            let (ca_der, leaf_der, key_der) = test_tls_material();
            let (addr, mut received) =
                spawn_tls_origin(&["h2", "http/1.1"], leaf_der, key_der).await;
            let forwarder = forwarder_trusting(ca_der);

            let response = get_h2(&forwarder, addr.port()).await;
            assert_eq!(response.status(), http::StatusCode::OK);
            assert_eq!(response.version(), Version::HTTP_2);
            let body = response
                .into_body()
                .collect()
                .await
                .expect("collect body")
                .to_bytes();
            assert_eq!(body, "ok");
            assert_eq!(received.recv().await, Some(Version::HTTP_2));
        }

        #[tokio::test]
        async fn h2_client_request_to_h2_only_tls_origin_negotiates_h2() {
            crate::ensure_crypto_provider();
            let (ca_der, leaf_der, key_der) = test_tls_material();
            let (addr, mut received) = spawn_tls_origin(&["h2"], leaf_der, key_der).await;
            let forwarder = forwarder_trusting(ca_der);

            let response = get_h2(&forwarder, addr.port()).await;
            assert_eq!(response.status(), http::StatusCode::OK);
            assert_eq!(response.version(), Version::HTTP_2);
            assert_eq!(received.recv().await, Some(Version::HTTP_2));
        }

        #[tokio::test]
        async fn h2_client_request_to_http1_only_alpn_tls_origin_uses_http1() {
            crate::ensure_crypto_provider();
            let (ca_der, leaf_der, key_der) = test_tls_material();
            let (addr, mut received) = spawn_tls_origin(&["http/1.1"], leaf_der, key_der).await;
            let forwarder = forwarder_trusting(ca_der);

            let response = get_h2(&forwarder, addr.port()).await;
            assert_eq!(response.status(), http::StatusCode::OK);
            assert_eq!(response.version(), Version::HTTP_11);
            assert_eq!(received.recv().await, Some(Version::HTTP_11));
        }

        #[tokio::test]
        async fn tls_origin_without_common_alpn_fails_request() {
            crate::ensure_crypto_provider();
            let (ca_der, leaf_der, key_der) = test_tls_material();
            let (addr, mut received) = spawn_tls_origin(&["spdy/3.1"], leaf_der, key_der).await;
            let forwarder = forwarder_trusting(ca_der);

            let result = get_h2_result(&forwarder, addr.port()).await;
            assert!(
                result.is_err(),
                "upstream ALPN mismatch must fail the request"
            );
            assert!(
                received.try_recv().is_err(),
                "no HTTP request may reach an origin with no common ALPN"
            );
        }

        #[tokio::test]
        async fn upstream_untrusted_certificate_is_rejected() {
            crate::ensure_crypto_provider();
            let (trusted_ca, _, _) = test_tls_material();
            let (_, untrusted_leaf, untrusted_key) = test_tls_material();
            let (addr, mut received) =
                spawn_tls_origin(&["h2", "http/1.1"], untrusted_leaf, untrusted_key).await;
            let forwarder = forwarder_trusting(trusted_ca);

            let result = get_h2_result(&forwarder, addr.port()).await;
            let error = match result {
                Ok(_) => panic!("untrusted upstream certificate must be rejected"),
                Err(error) => error,
            };
            assert!(
                matches!(error, ProxyError::FailedToFetchFromUpstream(_)),
                "unexpected error variant: {error:?}"
            );
            assert!(
                received.try_recv().is_err(),
                "no HTTP request may reach an untrusted origin"
            );
        }
    }
}
