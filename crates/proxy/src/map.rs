use crate::rewrite::pattern_matches;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::persistence;

const MAP_RULES_FILE: &str = "map_rules.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapLocalRule {
    pub id: String,
    pub name: String,
    pub url_pattern: String,
    pub local_path: String,
    pub enabled: bool,
}

impl MapLocalRule {
    pub fn new(name: String, url_pattern: String, local_path: String) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            url_pattern,
            local_path,
            enabled: true,
        }
    }

    pub fn matches(&self, url: &str) -> bool {
        self.enabled && pattern_matches(&self.url_pattern, url)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapRemoteRule {
    pub id: String,
    pub name: String,
    pub url_pattern: String,
    pub target_url: String,
    pub enabled: bool,
}

impl MapRemoteRule {
    pub fn new(name: String, url_pattern: String, target_url: String) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            url_pattern,
            target_url,
            enabled: true,
        }
    }

    pub fn matches(&self, url: &str) -> bool {
        self.enabled && pattern_matches(&self.url_pattern, url)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapEngine {
    pub local_rules: Vec<MapLocalRule>,
    pub remote_rules: Vec<MapRemoteRule>,
}

impl MapEngine {
    pub fn new() -> Self {
        Self {
            local_rules: Vec::new(),
            remote_rules: Vec::new(),
        }
    }

    pub fn load() -> Self {
        persistence::load_json(MAP_RULES_FILE).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), anyhow::Error> {
        persistence::save_json(MAP_RULES_FILE, self)
    }

    pub fn find_local(&self, url: &str) -> Option<&MapLocalRule> {
        self.local_rules.iter().find(|r| r.matches(url))
    }

    pub fn find_remote(&self, url: &str) -> Option<&MapRemoteRule> {
        self.remote_rules.iter().find(|r| r.matches(url))
    }
}

impl Default for MapEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_map_local_matching() {
        let rule = MapLocalRule::new(
            "test".to_string(),
            "/api/".to_string(),
            "/local/mock.json".to_string(),
        );
        assert!(rule.matches("/api/users"));
        assert!(!rule.matches("/other"));
    }

    #[test]
    fn test_map_remote_matching() {
        let rule = MapRemoteRule::new(
            "test".to_string(),
            "old-host.com".to_string(),
            "https://new-host.com".to_string(),
        );
        assert!(rule.matches("https://old-host.com/api"));
        assert!(!rule.matches("https://other.com/api"));
    }

    #[test]
    fn test_map_engine() {
        let mut engine = MapEngine::new();
        engine.local_rules.push(MapLocalRule::new(
            "local".to_string(),
            "/mock/".to_string(),
            "/tmp/mock.json".to_string(),
        ));
        engine.remote_rules.push(MapRemoteRule::new(
            "remote".to_string(),
            "old.com".to_string(),
            "https://new.com".to_string(),
        ));
        assert!(engine.find_local("/mock/data").is_some());
        assert!(engine.find_remote("https://old.com/api").is_some());
        assert!(engine.find_local("/other/path").is_none());
    }
}
