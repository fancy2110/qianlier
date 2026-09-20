use crate::rewrite::pattern_matches;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::{broadcast, oneshot};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BreakpointRule {
    pub id: String,
    pub name: String,
    pub url_pattern: String,
    pub method: Option<String>,
    pub phase: BreakpointPhase,
    pub enabled: bool,
}

impl BreakpointRule {
    pub fn new(name: String, url_pattern: String, phase: BreakpointPhase) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            url_pattern,
            method: None,
            phase,
            enabled: true,
        }
    }

    pub fn matches(&self, method: &str, url: &str, phase: BreakpointPhase) -> bool {
        if !self.enabled || !(self.phase == phase || self.phase == BreakpointPhase::Both) {
            return false;
        }
        if let Some(ref m) = self.method {
            if !m.eq_ignore_ascii_case(method) {
                return false;
            }
        }
        if self.url_pattern.is_empty() {
            return true;
        }
        pattern_matches(&self.url_pattern, url)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreakpointPhase {
    #[serde(alias = "Request")]
    Request,
    #[serde(alias = "Response")]
    Response,
    /// Match both the request and response phase.
    #[serde(alias = "Both")]
    Both,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreakpointMessage {
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
    pub headers: HashMap<String, Vec<String>>,
    pub body: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreakpointHit {
    pub id: String,
    pub rule_id: String,
    pub phase: BreakpointPhase,
    pub message: BreakpointMessage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum BreakpointDecision {
    Forward,
    ReplaceAndForward { message: BreakpointMessage },
    Abort,
}

pub struct BreakpointCoordinator {
    hit_tx: broadcast::Sender<BreakpointHit>,
    pending: Mutex<HashMap<String, oneshot::Sender<BreakpointDecision>>>,
    timeout: Duration,
}

impl BreakpointCoordinator {
    pub fn new(timeout: Duration) -> Self {
        let (hit_tx, _) = broadcast::channel(64);
        Self {
            hit_tx,
            pending: Mutex::new(HashMap::new()),
            timeout,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<BreakpointHit> {
        self.hit_tx.subscribe()
    }

    pub async fn pause(&self, mut hit: BreakpointHit) -> BreakpointDecision {
        hit.id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        if let Ok(mut pending) = self.pending.lock() {
            pending.insert(hit.id.clone(), tx);
        } else {
            return BreakpointDecision::Abort;
        }
        let _ = self.hit_tx.send(hit.clone());
        let result = tokio::time::timeout(self.timeout, rx).await;
        if let Ok(mut pending) = self.pending.lock() {
            pending.remove(&hit.id);
        }
        match result {
            Ok(Ok(decision)) => decision,
            _ => BreakpointDecision::Abort,
        }
    }

    pub fn respond(&self, id: &str, decision: BreakpointDecision) -> anyhow::Result<()> {
        let sender = self
            .pending
            .lock()
            .map_err(|error| anyhow::anyhow!(error.to_string()))?
            .remove(id)
            .ok_or_else(|| anyhow::anyhow!("Breakpoint hit is stale or already resolved: {id}"))?;
        sender
            .send(decision)
            .map_err(|_| anyhow::anyhow!("Breakpoint waiter is no longer active: {id}"))
    }

    pub fn cancel_all(&self) {
        if let Ok(mut pending) = self.pending.lock() {
            for (_, sender) in pending.drain() {
                let _ = sender.send(BreakpointDecision::Abort);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct BreakpointEngine {
    rules: Vec<BreakpointRule>,
}

impl BreakpointEngine {
    pub fn new() -> Self {
        Self { rules: Vec::new() }
    }

    pub fn set_rules(&mut self, rules: Vec<BreakpointRule>) {
        self.rules = rules;
    }

    pub fn rules(&self) -> &[BreakpointRule] {
        &self.rules
    }

    pub fn add_rule(&mut self, rule: BreakpointRule) {
        self.rules.push(rule);
    }

    pub fn remove_rule(&mut self, id: &str) {
        self.rules.retain(|r| r.id != id);
    }

    pub fn should_break(
        &self,
        method: &str,
        url: &str,
        phase: BreakpointPhase,
    ) -> Option<&BreakpointRule> {
        self.rules.iter().find(|r| r.matches(method, url, phase))
    }
}

impl Default for BreakpointEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_breakpoint_rule_matching() {
        let rule = BreakpointRule::new(
            "test".to_string(),
            "api".to_string(),
            BreakpointPhase::Request,
        );
        assert!(rule.matches("GET", "/api/v1/users", BreakpointPhase::Request));
        assert!(!rule.matches("GET", "/api/v1/users", BreakpointPhase::Response));
        assert!(!rule.matches("GET", "/other", BreakpointPhase::Request));
    }

    #[test]
    fn test_breakpoint_rule_both_phase() {
        let rule =
            BreakpointRule::new("test".to_string(), "api".to_string(), BreakpointPhase::Both);
        assert!(rule.matches("GET", "/api/v1/users", BreakpointPhase::Request));
        assert!(rule.matches("GET", "/api/v1/users", BreakpointPhase::Response));
        assert!(!rule.matches("GET", "/other", BreakpointPhase::Request));
    }

    #[test]
    fn test_breakpoint_rule_method_filter() {
        let mut rule = BreakpointRule::new(
            "test".to_string(),
            "api".to_string(),
            BreakpointPhase::Request,
        );
        rule.method = Some("POST".to_string());
        assert!(rule.matches("POST", "/api/data", BreakpointPhase::Request));
        assert!(!rule.matches("GET", "/api/data", BreakpointPhase::Request));
    }

    #[test]
    fn test_engine_should_break() {
        let mut engine = BreakpointEngine::new();
        engine.add_rule(BreakpointRule::new(
            "test".to_string(),
            "api".to_string(),
            BreakpointPhase::Request,
        ));
        assert!(
            engine
                .should_break("GET", "/api/test", BreakpointPhase::Request)
                .is_some()
        );
        assert!(
            engine
                .should_break("GET", "/api/test", BreakpointPhase::Response)
                .is_none()
        );
        assert!(
            engine
                .should_break("GET", "/other", BreakpointPhase::Request)
                .is_none()
        );
    }

    fn hit() -> BreakpointHit {
        BreakpointHit {
            id: String::new(),
            rule_id: "rule-1".to_string(),
            phase: BreakpointPhase::Request,
            message: BreakpointMessage {
                method: "GET".to_string(),
                url: "/api".to_string(),
                status: None,
                headers: HashMap::new(),
                body: None,
            },
        }
    }

    #[tokio::test]
    async fn coordinator_routes_decisions_by_hit_id_and_rejects_stale_responses() {
        let coordinator = std::sync::Arc::new(BreakpointCoordinator::new(Duration::from_secs(1)));
        let mut hits = coordinator.subscribe();
        let waiting = {
            let coordinator = coordinator.clone();
            tokio::spawn(async move { coordinator.pause(hit()).await })
        };
        let emitted = hits.recv().await.expect("hit event");
        coordinator
            .respond(&emitted.id, BreakpointDecision::Forward)
            .expect("respond");
        assert_eq!(waiting.await.expect("waiter"), BreakpointDecision::Forward);
        assert!(
            coordinator
                .respond(&emitted.id, BreakpointDecision::Forward)
                .is_err()
        );
    }

    #[tokio::test]
    async fn coordinator_cancels_pending_hits() {
        let coordinator = std::sync::Arc::new(BreakpointCoordinator::new(Duration::from_secs(1)));
        let mut hits = coordinator.subscribe();
        let waiting = {
            let coordinator = coordinator.clone();
            tokio::spawn(async move { coordinator.pause(hit()).await })
        };
        hits.recv().await.expect("hit event");
        coordinator.cancel_all();
        assert_eq!(waiting.await.expect("waiter"), BreakpointDecision::Abort);
    }
}
