use super::model::{AppliedProxyEndpoint, NetworkServiceProxyState, SystemProxyBackendKind};

pub trait SystemProxyBackend: Send + Sync {
    fn kind(&self) -> SystemProxyBackendKind;
    fn primary_service(&self) -> Option<String> {
        None
    }
    fn list_services(&self) -> anyhow::Result<Vec<String>>;
    fn query_service(&self, service: &str) -> anyhow::Result<NetworkServiceProxyState>;
    fn apply_state(&self, state: &NetworkServiceProxyState) -> anyhow::Result<()>;

    /// Multi-command writers recheck each independent slot before changing it.
    fn apply_checked(
        &self,
        _expected: &NetworkServiceProxyState,
        state: &NetworkServiceProxyState,
    ) -> anyhow::Result<()> {
        self.apply_state(state)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnableSystemProxyRequest {
    pub service: String,
    pub endpoint: AppliedProxyEndpoint,
}
