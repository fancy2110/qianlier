use serde::{Deserialize, Serialize};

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
        if !self.enabled || self.phase != phase {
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
        url.contains(&self.url_pattern)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BreakpointPhase {
    Request,
    Response,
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
}
