use serde::{Deserialize, Serialize};

use crate::persistence;

const REWRITE_RULES_FILE: &str = "rewrite_rules.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RewriteRule {
    pub id: String,
    pub name: String,
    pub url_pattern: String,
    pub method: Option<String>,
    pub actions: Vec<RewriteAction>,
    pub enabled: bool,
}

impl RewriteRule {
    pub fn new(name: String, url_pattern: String) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            url_pattern,
            method: None,
            actions: Vec::new(),
            enabled: true,
        }
    }

    pub fn matches(&self, method: &str, url: &str) -> bool {
        if !self.enabled {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RewriteAction {
    SetHeader { name: String, value: String },
    RemoveHeader { name: String },
    SetUrl { url: String },
    SetBody { body: String },
    SetStatus { code: u16 },
    SetQuery { key: String, value: String },
    RemoveQuery { key: String },
}

impl RewriteAction {
    pub fn action_type(&self) -> &str {
        match self {
            RewriteAction::SetHeader { .. } => "Set Header",
            RewriteAction::RemoveHeader { .. } => "Remove Header",
            RewriteAction::SetUrl { .. } => "Set URL",
            RewriteAction::SetBody { .. } => "Set Body",
            RewriteAction::SetStatus { .. } => "Set Status",
            RewriteAction::SetQuery { .. } => "Set Query",
            RewriteAction::RemoveQuery { .. } => "Remove Query",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RewriteEngine {
    rules: Vec<RewriteRule>,
}

impl RewriteEngine {
    pub fn new() -> Self {
        Self { rules: Vec::new() }
    }

    pub fn load() -> Self {
        let rules: Vec<RewriteRule> = persistence::load_json(REWRITE_RULES_FILE).unwrap_or_default();
        Self { rules }
    }

    pub fn save(&self) -> Result<(), anyhow::Error> {
        persistence::save_json(REWRITE_RULES_FILE, &self.rules)
    }

    pub fn set_rules(&mut self, rules: Vec<RewriteRule>) {
        self.rules = rules;
    }

    pub fn rules(&self) -> &[RewriteRule] {
        &self.rules
    }

    pub fn add_rule(&mut self, rule: RewriteRule) {
        self.rules.push(rule);
    }

    pub fn remove_rule(&mut self, id: &str) {
        self.rules.retain(|r| r.id != id);
    }

    pub fn find_matching(&self, method: &str, url: &str) -> Vec<&RewriteRule> {
        self.rules.iter().filter(|r| r.matches(method, url)).collect()
    }
}

impl Default for RewriteEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rewrite_rule_matching() {
        let rule = RewriteRule::new("test".to_string(), "api".to_string());
        assert!(rule.matches("GET", "/api/v1/users"));
        assert!(!rule.matches("GET", "/other"));
    }

    #[test]
    fn test_rewrite_engine() {
        let mut engine = RewriteEngine::new();
        engine.add_rule(RewriteRule::new("r1".to_string(), "api".to_string()));
        engine.add_rule(RewriteRule::new("r2".to_string(), "static".to_string()));
        let matches = engine.find_matching("GET", "/api/test");
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].name, "r1");
    }

    #[test]
    fn test_rewrite_action_types() {
        let actions = vec![
            RewriteAction::SetHeader { name: "X-Custom".to_string(), value: "1".to_string() },
            RewriteAction::SetStatus { code: 200 },
            RewriteAction::SetBody { body: "ok".to_string() },
        ];
        assert_eq!(actions[0].action_type(), "Set Header");
        assert_eq!(actions[1].action_type(), "Set Status");
        assert_eq!(actions[2].action_type(), "Set Body");
    }
}
