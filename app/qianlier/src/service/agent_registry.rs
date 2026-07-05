use settings::{DaoSettings, NetworkMode};

use super::agent::NetAgent;

pub(crate) type AgentFactory = fn(Option<&DaoSettings>) -> Box<dyn NetAgent>;

pub(crate) struct AgentEntry {
    pub mode: NetworkMode,
    pub factory: AgentFactory,
}

inventory::collect!(AgentEntry);

#[macro_export]
macro_rules! define_agent {
    (mode: $mode:expr, factory: $factory:ident) => {
        $crate::service::agent_registry::private::inventory::submit! {
            $crate::service::agent_registry::AgentEntry {
                mode: $mode,
                factory: $factory as $crate::service::agent_registry::AgentFactory,
            }
        }
    };
}

pub mod private {
    pub use inventory;
}
