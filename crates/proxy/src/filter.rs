use regex::Regex;
use tracing::debug;

#[derive(Debug, Clone)]
pub struct ProxyFilter {
    pub url_allowlist: Vec<String>,
    pub url_blocklist: Vec<String>,
    pub host_allowlist: Vec<String>,
    pub host_blocklist: Vec<String>,
}

impl Default for ProxyFilter {
    fn default() -> Self {
        Self {
            url_allowlist: Vec::new(),
            url_blocklist: Vec::new(),
            host_allowlist: Vec::new(),
            host_blocklist: Vec::new(),
        }
    }
}

impl ProxyFilter {
    pub fn is_empty(&self) -> bool {
        self.url_allowlist.is_empty()
            && self.url_blocklist.is_empty()
            && self.host_allowlist.is_empty()
            && self.host_blocklist.is_empty()
    }

    pub fn is_allowed(&self, url: &str, host: &str) -> bool {
        if !self.host_allowlist.is_empty() && !self.match_any(&self.host_allowlist, host) {
            debug!("Host '{}' not in allowlist, blocking", host);
            return false;
        }

        if !self.host_blocklist.is_empty() && self.match_any(&self.host_blocklist, host) {
            debug!("Host '{}' in blocklist, blocking", host);
            return false;
        }

        if !self.url_blocklist.is_empty() && self.match_any(&self.url_blocklist, url) {
            debug!("URL '{}' in blocklist, blocking", url);
            return false;
        }

        if !self.url_allowlist.is_empty() && !self.match_any(&self.url_allowlist, url) {
            debug!("URL '{}' not in allowlist, blocking", url);
            return false;
        }

        true
    }

    fn match_any(&self, patterns: &[String], value: &str) -> bool {
        patterns.iter().any(|pattern| {
            if let Ok(re) = compile_pattern(pattern) {
                re.is_match(value)
            } else {
                value.contains(pattern.as_str())
            }
        })
    }
}

fn compile_pattern(pattern: &str) -> Result<Regex, regex::Error> {
    if pattern.len() >= 2 && pattern.starts_with('/') && pattern.ends_with('/') {
        let inner = &pattern[1..pattern.len() - 1];
        Regex::new(inner)
    } else if pattern.contains('*') {
        let escaped = regex::escape(pattern);
        let glob_re = escaped.replace(r"\*", ".*");
        Regex::new(&format!("^{}$", glob_re))
    } else {
        Regex::new(&regex::escape(pattern))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_filter_allows_all() {
        let filter = ProxyFilter::default();
        assert!(filter.is_allowed("https://example.com/path", "example.com"));
    }

    #[test]
    fn test_host_allowlist() {
        let filter = ProxyFilter {
            host_allowlist: vec!["example.com".to_string()],
            ..Default::default()
        };
        assert!(filter.is_allowed("https://example.com/path", "example.com"));
        assert!(!filter.is_allowed("https://other.com/path", "other.com"));
    }

    #[test]
    fn test_host_blocklist() {
        let filter = ProxyFilter {
            host_blocklist: vec!["blocked.com".to_string()],
            ..Default::default()
        };
        assert!(filter.is_allowed("https://example.com/path", "example.com"));
        assert!(!filter.is_allowed("https://blocked.com/path", "blocked.com"));
    }

    #[test]
    fn test_url_blocklist() {
        let filter = ProxyFilter {
            url_blocklist: vec!["/admin".to_string()],
            ..Default::default()
        };
        assert!(filter.is_allowed("https://example.com/home", "example.com"));
        assert!(!filter.is_allowed("https://example.com/admin", "example.com"));
    }

    #[test]
    fn test_url_allowlist() {
        let filter = ProxyFilter {
            url_allowlist: vec!["/api".to_string()],
            ..Default::default()
        };
        assert!(filter.is_allowed("https://example.com/api/v1", "example.com"));
        assert!(!filter.is_allowed("https://example.com/home", "example.com"));
    }

    #[test]
    fn test_regex_pattern() {
        let filter = ProxyFilter {
            url_blocklist: vec!["/api/.*/admin".to_string()],
            ..Default::default()
        };
        assert!(filter.is_allowed("https://example.com/api/v1/users", "example.com"));
    }

    #[test]
    fn test_wildcard_pattern() {
        let filter = ProxyFilter {
            host_allowlist: vec!["*.example.com".to_string()],
            ..Default::default()
        };
        assert!(filter.is_allowed("https://sub.example.com/path", "sub.example.com"));
        assert!(filter.is_allowed("https://api.example.com/path", "api.example.com"));
        assert!(!filter.is_allowed("https://other.com/path", "other.com"));
    }

    #[test]
    fn test_allowlist_priority() {
        let filter = ProxyFilter {
            host_allowlist: vec!["example.com".to_string()],
            host_blocklist: vec!["example.com".to_string()],
            ..Default::default()
        };
        assert!(!filter.is_allowed("https://example.com/path", "example.com"));
    }
}
