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
}
