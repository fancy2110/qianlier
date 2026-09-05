use regex::Regex;
use http::uri::Uri;
use http::{HeaderMap, HeaderValue, StatusCode};
use serde::{Deserialize, Serialize};

use crate::persistence;

/// Pattern matching utilities supporting wildcards and exact matching.
/// 
/// Matching rules:
/// - `*foo` → matches URLs ending with "foo"
/// - `foo*` → matches URLs starting with "foo"
/// - `*foo*` → matches URLs containing "foo" (same as just "foo")
/// - `^https?://example.com$` → exact regex match
/// - default: substring contains (backward compatible)
pub fn pattern_matches(pattern: &str, url: &str) -> bool {
    if pattern.is_empty() {
        return true;
    }
    
    // Check for exact match with regex (pattern starts with ^ and ends with $)
    if pattern.starts_with('^') && pattern.ends_with('$') {
        if let Ok(re) = Regex::new(pattern) {
            return re.is_match(url);
        }
        // Fallback to literal matching if regex compilation fails
        return *url == pattern[1..pattern.len() - 1];
    }
    
    // Check for wildcard patterns
    if pattern.starts_with('*') && pattern.ends_with('*') {
        let middle = &pattern[1..pattern.len() - 1];
        return url.contains(middle);
    }
    
    if pattern.starts_with('*') {
        let suffix = &pattern[1..];
        return url.ends_with(suffix);
    }
    
    if pattern.ends_with('*') {
        let prefix = &pattern[0..pattern.len() - 1];
        return url.starts_with(prefix);
    }
    
    // Default: substring contains (backward compatible)
    return url.contains(pattern);
}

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
        pattern_matches(&self.url_pattern, url)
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

    pub fn apply_to_request(
        &self,
        headers: &mut HeaderMap,
        uri: &mut Uri,
        body: &mut Option<Vec<u8>>,
    ) {
        match self {
            RewriteAction::SetHeader { name, value } => {
                if let Ok(header_name) = name.parse::<http::header::HeaderName>() {
                    if let Ok(header_value) = HeaderValue::from_str(value) {
                        headers.insert(header_name, header_value);
                    }
                }
            }
            RewriteAction::RemoveHeader { name } => {
                if let Ok(header_name) = name.parse::<http::header::HeaderName>() {
                    headers.remove(&header_name);
                }
            }
            RewriteAction::SetUrl { url } => {
                if let Ok(new_uri) = url.parse::<Uri>() {
                    *uri = new_uri;
                }
            }
            RewriteAction::SetBody { body: body_str } => {
                *body = Some(body_str.clone().into_bytes());
            }
            RewriteAction::SetQuery { key, value } => {
                set_query_param(uri, key, Some(value));
            }
            RewriteAction::RemoveQuery { key } => {
                set_query_param(uri, key, None);
            }
            RewriteAction::SetStatus { .. } => {
                // not applicable to request
            }
        }
    }

    pub fn apply_to_response(
        &self,
        status: &mut StatusCode,
        headers: &mut HeaderMap,
        body: &mut Vec<u8>,
    ) {
        match self {
            RewriteAction::SetHeader { name, value } => {
                if let Ok(header_name) = name.parse::<http::header::HeaderName>() {
                    if let Ok(header_value) = HeaderValue::from_str(value) {
                        headers.insert(header_name, header_value);
                    }
                }
            }
            RewriteAction::RemoveHeader { name } => {
                if let Ok(header_name) = name.parse::<http::header::HeaderName>() {
                    headers.remove(&header_name);
                }
            }
            RewriteAction::SetStatus { code } => {
                *status = StatusCode::from_u16(*code).unwrap_or(StatusCode::OK);
            }
            RewriteAction::SetBody { body: body_str } => {
                *body = body_str.clone().into_bytes();
            }
            _ => {
                // SetUrl, SetQuery, RemoveQuery not applicable to response
            }
        }
    }
}

/// Modify a query parameter in a URI.
/// If `value` is Some, set/replace the parameter.
/// If `value` is None, remove the parameter.
fn set_query_param(uri: &mut Uri, key: &str, value: Option<&str>) {
    let uri_str = uri.to_string();
    let (base, query_part) = match uri_str.split_once('?') {
        Some((b, q)) => (b, q),
        None => (uri_str.as_str(), ""),
    };

    let mut pairs: Vec<(String, String)> = if query_part.is_empty() {
        Vec::new()
    } else {
        query_part
            .split('&')
            .filter_map(|pair| {
                let mut parts = pair.splitn(2, '=');
                let k = parts.next()?;
                let v = parts.next().unwrap_or("");
                Some((k.to_string(), v.to_string()))
            })
            .collect()
    };

    match value {
        Some(v) => {
            let mut found = false;
            for (k, old_v) in pairs.iter_mut() {
                if k == key {
                    *old_v = v.to_string();
                    found = true;
                    break;
                }
            }
            if !found {
                pairs.push((key.to_string(), v.to_string()));
            }
        }
        None => {
            pairs.retain(|(k, _)| k != key);
        }
    }

    let new_uri_str = if pairs.is_empty() {
        base.to_string()
    } else {
        let query: Vec<String> = pairs.iter().map(|(k, v)| format!("{}={}", k, v)).collect();
        format!("{}?{}", base, query.join("&"))
    };

    if let Ok(new_uri) = new_uri_str.parse::<Uri>() {
        *uri = new_uri;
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
        let rules: Vec<RewriteRule> =
            persistence::load_json(REWRITE_RULES_FILE).unwrap_or_default();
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
        self.rules
            .iter()
            .filter(|r| r.matches(method, url))
            .collect()
    }

    pub fn apply_request(
        &self,
        method: &str,
        url: &str,
        headers: &mut HeaderMap,
        uri: &mut Uri,
        body: &mut Option<Vec<u8>>,
    ) {
        for rule in self.find_matching(method, url) {
            for action in &rule.actions {
                action.apply_to_request(headers, uri, body);
            }
        }
    }

    pub fn apply_response(
        &self,
        method: &str,
        url: &str,
        status: &mut StatusCode,
        headers: &mut HeaderMap,
        body: &mut Vec<u8>,
    ) {
        for rule in self.find_matching(method, url) {
            for action in &rule.actions {
                action.apply_to_response(status, headers, body);
            }
        }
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
        let actions = [
            RewriteAction::SetHeader {
                name: "X-Custom".to_string(),
                value: "1".to_string(),
            },
            RewriteAction::SetStatus { code: 200 },
            RewriteAction::SetBody {
                body: "ok".to_string(),
            },
        ];
        assert_eq!(actions[0].action_type(), "Set Header");
        assert_eq!(actions[1].action_type(), "Set Status");
        assert_eq!(actions[2].action_type(), "Set Body");
    }
}
