use thiserror::Error;

pub type ProxyResult<T> = std::result::Result<T, ProxyError>;

#[derive(Debug, Error)]
pub enum ProxyError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Cannot listen on {addr}: {source}")]
    Listen {
        addr: std::net::SocketAddr,
        source: std::io::Error,
    },

    #[error("Failed to TLS handshake: {0}")]
    FailedToTlsHandshake(String),

    #[error("No server name in ClientHello")]
    NoServerNameInClientHello,

    #[error("No TLS serving app: {0}")]
    NoTlsServingApp(String),

    #[error("No default crypto provider")]
    NoDefaultCryptoProvider,

    #[error("Failed to build server config: {0}")]
    FailedToBuildServerConfig(String),

    #[error("Hyper body manipulation error: {0}")]
    HyperBodyManipulationError(String),

    #[error("Hyper body error: {0}")]
    HyperBodyError(#[from] hyper::Error),

    #[error("HTTP error: {0}")]
    HttpError(#[from] http::Error),

    #[error("Failed to build forwarder: {0}")]
    FailedToBuildForwarder(String),

    #[error("Failed to fetch from upstream: {0}")]
    FailedToFetchFromUpstream(String),

    #[error("Failed to upgrade request: {0}")]
    FailedToUpgradeRequest(String),

    #[error("Failed to upgrade response: {0}")]
    FailedToUpgradeResponse(String),

    #[error("Failed to copy bidirectional: {0}")]
    FailedToCopyBidirectional(String),

    #[error("Invalid host in request header")]
    InvalidHostInRequestHeader,

    #[error("No matching backend app")]
    NoMatchingBackendApp,

    #[error("No upstream candidates")]
    NoUpstreamCandidates,

    #[error("Failed to generate upstream request: {0}")]
    FailedToGenerateUpstreamRequest(String),

    #[error("Failed to get response from backend: {0}")]
    FailedToGetResponseFromBackend(String),

    #[error("Failed to generate downstream response: {0}")]
    FailedToGenerateDownstreamResponse(String),

    #[error("Failed to upgrade: {0}")]
    FailedToUpgrade(String),

    #[error("SNI host inconsistency")]
    SniHostInconsistency,

    #[error("Invalid URI: {0}")]
    InvalidUri(String),

    #[error("Invalid header value: {0}")]
    InvalidHeaderValue(#[from] http::header::InvalidHeaderValue),

    #[error("Invalid header name: {0}")]
    InvalidHeaderName(#[from] http::header::InvalidHeaderName),

    #[error("Storage error: {0}")]
    StorageError(String),

    #[error("Serialization error: {0}")]
    SerializationError(String),

    #[error("Record not found: {0}")]
    RecordNotFound(String),

    #[error("Configuration error: {0}")]
    ConfigError(String),

    #[error("Request blocked by proxy rules: {0}")]
    RequestBlocked(String),

    #[error("Connection timeout")]
    ConnectionTimeout,

    #[error("Max clients exceeded")]
    MaxClientsExceeded,

    #[error("Infallible")]
    Infallible(#[from] std::convert::Infallible),
}

impl From<ProxyError> for http::StatusCode {
    fn from(e: ProxyError) -> Self {
        match e {
            ProxyError::InvalidHostInRequestHeader => http::StatusCode::BAD_REQUEST,
            ProxyError::NoMatchingBackendApp => http::StatusCode::NOT_FOUND,
            ProxyError::NoUpstreamCandidates => http::StatusCode::BAD_GATEWAY,
            ProxyError::FailedToGenerateUpstreamRequest(_) => http::StatusCode::BAD_REQUEST,
            ProxyError::FailedToGetResponseFromBackend(_) => http::StatusCode::BAD_GATEWAY,
            ProxyError::FailedToGenerateDownstreamResponse(_) => {
                http::StatusCode::INTERNAL_SERVER_ERROR
            }
            ProxyError::FailedToUpgrade(_) => http::StatusCode::BAD_REQUEST,
            ProxyError::SniHostInconsistency => http::StatusCode::MISDIRECTED_REQUEST,
            ProxyError::ConnectionTimeout => http::StatusCode::GATEWAY_TIMEOUT,
            ProxyError::MaxClientsExceeded => http::StatusCode::SERVICE_UNAVAILABLE,
            ProxyError::RequestBlocked(_) => http::StatusCode::FORBIDDEN,
            _ => http::StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}
