//! Originating-application attribution for proxied connections.
//!
//! The proxy engine stays platform agnostic; the host supplies the concrete
//! resolver. On macOS this is a `libproc` socket-FD scan (the same data
//! exposed by `lsof -i`); other platforms attribute nothing.

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
pub(crate) fn default_resolver() -> std::sync::Arc<dyn proxy::ClientAppResolver> {
    std::sync::Arc::new(macos::ProcClientAppResolver::new())
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn default_resolver() -> std::sync::Arc<dyn proxy::ClientAppResolver> {
    std::sync::Arc::new(proxy::NoopClientAppResolver)
}
