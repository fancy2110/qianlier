use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterModel {
    pub text: String,
    pub status_codes: Vec<u16>,
    pub methods: Vec<String>,
    pub min_size_bytes: Option<u64>,
    pub max_size_bytes: Option<u64>,
    pub min_duration_ms: Option<u64>,
    pub max_duration_ms: Option<u64>,
    pub regex: Option<String>,
    pub only_errors: bool,
    pub only_ssl: bool,
}

impl Default for FilterModel {
    fn default() -> Self {
        Self {
            text: String::new(),
            status_codes: Vec::new(),
            methods: Vec::new(),
            min_size_bytes: None,
            max_size_bytes: None,
            min_duration_ms: None,
            max_duration_ms: None,
            regex: None,
            only_errors: false,
            only_ssl: false,
        }
    }
}

impl FilterModel {
    pub fn matches(&self, method: &str, url: &str, status_code: u16, size_bytes: u64, duration_ms: u64, is_ssl: bool) -> bool {
        if !self.text.is_empty() {
            let lt = self.text.to_lowercase();
            if !url.to_lowercase().contains(&lt) && !method.to_lowercase().contains(&lt) {
                return false;
            }
        }
        if !self.status_codes.is_empty() && !self.status_codes.contains(&status_code) {
            return false;
        }
        if !self.methods.is_empty() && !self.methods.iter().any(|m| m.eq_ignore_ascii_case(method)) {
            return false;
        }
        if let Some(min) = self.min_size_bytes {
            if size_bytes < min { return false; }
        }
        if let Some(max) = self.max_size_bytes {
            if size_bytes > max { return false; }
        }
        if let Some(min) = self.min_duration_ms {
            if duration_ms < min { return false; }
        }
        if let Some(max) = self.max_duration_ms {
            if duration_ms > max { return false; }
        }
        if self.only_errors && (200..400).contains(&status_code) {
            return false;
        }
        if self.only_ssl && !is_ssl {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_filter() -> FilterModel { FilterModel::default() }

    #[test]
    fn test_filter_text_match() {
        let f = FilterModel { text: "api".into(), ..Default::default() };
        assert!(f.matches("GET", "/api/users", 200, 0, 0, false));
        assert!(!f.matches("GET", "/other", 200, 0, 0, false));
    }

    #[test]
    fn test_filter_status_code() {
        let f = FilterModel { status_codes: vec![404, 500], ..Default::default() };
        assert!(f.matches("GET", "/x", 404, 0, 0, false));
        assert!(!f.matches("GET", "/x", 200, 0, 0, false));
    }

    #[test]
    fn test_filter_method() {
        let f = FilterModel { methods: vec!["POST".into()], ..Default::default() };
        assert!(f.matches("POST", "/x", 200, 0, 0, false));
        assert!(!f.matches("GET", "/x", 200, 0, 0, false));
    }

    #[test]
    fn test_filter_only_errors() {
        let f = FilterModel { only_errors: true, ..Default::default() };
        assert!(f.matches("GET", "/x", 500, 0, 0, false));
        assert!(!f.matches("GET", "/x", 200, 0, 0, false));
    }

    #[test]
    fn test_filter_size_range() {
        let f = FilterModel { min_size_bytes: Some(100), max_size_bytes: Some(1000), ..Default::default() };
        assert!(f.matches("GET", "/x", 200, 500, 0, false));
        assert!(!f.matches("GET", "/x", 200, 50, 0, false));
    }
}
