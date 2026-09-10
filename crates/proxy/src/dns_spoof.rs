use crate::rewrite::pattern_matches;
use serde::{Deserialize, Serialize};

use crate::persistence;

const DNS_SPOOF_FILE: &str = "dns_spoof_rules.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DnsSpoofRule {
    pub id: String,
    pub name: String,
    pub host_pattern: String,
    pub target_ip: String,
    pub enabled: bool,
}

impl DnsSpoofRule {
    pub fn new(name: String, host_pattern: String, target_ip: String) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            host_pattern,
            target_ip,
            enabled: true,
        }
    }

    pub fn matches(&self, host: &str) -> bool {
        self.enabled && (self.host_pattern.is_empty() || pattern_matches(&self.host_pattern, host))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DnsSpoofEngine {
    pub rules: Vec<DnsSpoofRule>,
}

impl DnsSpoofEngine {
    pub fn new() -> Self {
        Self { rules: Vec::new() }
    }

    pub fn load() -> Self {
        let rules: Vec<DnsSpoofRule> = persistence::load_json(DNS_SPOOF_FILE).unwrap_or_default();
        Self { rules }
    }

    pub fn save(&self) -> Result<(), anyhow::Error> {
        persistence::save_json(DNS_SPOOF_FILE, &self.rules)
    }

    pub fn add_rule(&mut self, rule: DnsSpoofRule) {
        self.rules.push(rule);
    }

    pub fn set_rules(&mut self, rules: Vec<DnsSpoofRule>) {
        self.rules = rules;
    }

    pub fn remove_rule(&mut self, id: &str) {
        self.rules.retain(|r| r.id != id);
    }

    pub fn resolve(&self, host: &str) -> Option<&str> {
        self.rules
            .iter()
            .find(|r| r.matches(host))
            .map(|r| r.target_ip.as_str())
    }
}

impl Default for DnsSpoofEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dns_spoof_matching() {
        let rule = DnsSpoofRule::new(
            "test".to_string(),
            "example.com".to_string(),
            "127.0.0.1".to_string(),
        );
        assert!(rule.matches("example.com"));
        assert!(rule.matches("api.example.com"));
        assert!(!rule.matches("other.com"));
    }

    #[test]
    fn test_dns_spoof_resolve() {
        let mut engine = DnsSpoofEngine::new();
        engine.rules.push(DnsSpoofRule::new(
            "r1".to_string(),
            "evil.com".to_string(),
            "0.0.0.0".to_string(),
        ));
        assert_eq!(engine.resolve("evil.com"), Some("0.0.0.0"));
        assert_eq!(engine.resolve("good.com"), None);
    }
}
