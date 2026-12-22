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
    ReplaceAndForward {
        message: BreakpointMessage,
    },
    /// Native only. Authorize against the saved revision before resolving.
    #[serde(skip)]
    Script {
        script: Box<crate::request_script::RequestScript>,
    },
    Abort,
}

struct Pending {
    sender: oneshot::Sender<BreakpointDecision>,
    response_editable: Option<bool>,
}

pub struct BreakpointCoordinator {
    hit_tx: broadcast::Sender<BreakpointHit>,
    pending: Mutex<HashMap<String, Pending>>,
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
            pending.insert(
                hit.id.clone(),
                Pending {
                    sender: tx,
                    response_editable: (hit.phase == BreakpointPhase::Response)
                        .then_some(hit.message.body.is_some()),
                },
            );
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
        let mut pending = self
            .pending
            .lock()
            .map_err(|error| anyhow::anyhow!(error.to_string()))?;
        if matches!(decision, BreakpointDecision::Script { .. }) {
            anyhow::ensure!(
                pending
                    .get(id)
                    .is_some_and(|entry| entry.response_editable.is_none()),
                "Expected a pending request"
            );
        }
        if let (BreakpointDecision::ReplaceAndForward { message }, Some(editable)) = (
            &decision,
            pending.get(id).and_then(|entry| entry.response_editable),
        ) {
            anyhow::ensure!(
                editable,
                "Response body is unavailable for editing. Forward or abort."
            );
            anyhow::ensure!(
                message
                    .body
                    .as_ref()
                    .is_some_and(|body| body.len() <= crate::MAX_BODY_CAPTURE_SIZE),
                "Supply a complete response body up to 2 MiB."
            );
            if let Some(status) = message.status {
                http::StatusCode::from_u16(status)?;
            }
            for (name, values) in &message.headers {
                http::HeaderName::from_bytes(name.as_bytes())?;
                for value in values {
                    http::HeaderValue::from_str(value)?;
                }
            }
        }
        let entry = pending
            .remove(id)
            .ok_or_else(|| anyhow::anyhow!("Breakpoint hit is stale or already resolved: {id}"))?;
        entry
            .sender
            .send(decision)
            .map_err(|_| anyhow::anyhow!("Breakpoint waiter is no longer active: {id}"))
    }

    pub fn cancel_all(&self) {
        if let Ok(mut pending) = self.pending.lock() {
            for (_, entry) in pending.drain() {
                let _ = entry.sender.send(BreakpointDecision::Abort);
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
        let emitted = hits.recv().await.expect("hit event");
        coordinator.cancel_all();
        assert!(
            coordinator
                .respond(&emitted.id, BreakpointDecision::Forward)
                .is_err()
        );
        assert_eq!(waiting.await.expect("waiter"), BreakpointDecision::Abort);
    }

    #[tokio::test(start_paused = true)]
    async fn rejected_edits_keep_the_original_deadline_and_request_semantics() {
        use std::sync::Arc;
        let coordinator = Arc::new(BreakpointCoordinator::new(Duration::from_secs(60)));
        let mut hits = coordinator.subscribe();
        for phase in [BreakpointPhase::Request, BreakpointPhase::Response] {
            let mut original = hit();
            original.phase = phase;
            let worker = coordinator.clone();
            let waiting = tokio::spawn(async move { worker.pause(original).await });
            let emitted = hits.recv().await.unwrap();
            let edit = BreakpointDecision::ReplaceAndForward {
                message: emitted.message,
            };
            tokio::time::advance(Duration::from_secs(55)).await;
            let result = coordinator.respond(&emitted.id, edit.clone());
            if phase == BreakpointPhase::Request {
                result.unwrap();
                assert_eq!(waiting.await.unwrap(), edit);
            } else {
                assert!(result.is_err());
                tokio::time::advance(Duration::from_secs(6)).await;
                tokio::task::yield_now().await;
                assert!(waiting.is_finished());
                assert_eq!(waiting.await.unwrap(), BreakpointDecision::Abort);
                assert!(
                    coordinator
                        .respond(&emitted.id, BreakpointDecision::Forward)
                        .is_err()
                );
            }
        }
    }

    #[tokio::test]
    async fn only_one_decision_wins_after_rejected_edit() {
        let coordinator = std::sync::Arc::new(BreakpointCoordinator::new(Duration::from_secs(2)));
        let mut hits = coordinator.subscribe();
        let mut original = hit();
        original.phase = BreakpointPhase::Response;
        let worker = coordinator.clone();
        let waiting = tokio::spawn(async move { worker.pause(original).await });
        let emitted = hits.recv().await.unwrap();
        assert!(
            coordinator
                .respond(
                    &emitted.id,
                    BreakpointDecision::ReplaceAndForward {
                        message: emitted.message
                    }
                )
                .is_err()
        );
        let outcomes = std::thread::scope(|scope| {
            let a = scope.spawn(|| coordinator.respond(&emitted.id, BreakpointDecision::Forward));
            let b = scope.spawn(|| coordinator.respond(&emitted.id, BreakpointDecision::Abort));
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_ne!(outcomes.0.is_ok(), outcomes.1.is_ok());
        assert_eq!(
            waiting.await.unwrap(),
            if outcomes.0.is_ok() {
                BreakpointDecision::Forward
            } else {
                BreakpointDecision::Abort
            }
        );
    }
}
