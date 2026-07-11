use super::model::{AppliedProxyEndpoint, NetworkServiceProxyState, SystemProxyBackendKind};

pub trait SystemProxyBackend: Send + Sync {
    fn kind(&self) -> SystemProxyBackendKind;
    fn list_services(&self) -> anyhow::Result<Vec<String>>;
    fn query_service(&self, service: &str) -> anyhow::Result<NetworkServiceProxyState>;
    fn apply_state(&self, state: &NetworkServiceProxyState) -> anyhow::Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnableSystemProxyRequest {
    pub service: String,
    pub endpoint: AppliedProxyEndpoint,
}
