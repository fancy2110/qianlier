use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepeatRequest {
    pub id: String,
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    pub repeat_count: u32,
    pub interval_ms: u64,
    pub concurrency: u32,
}

impl RepeatRequest {
    pub fn new_single(method: String, url: String) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            method,
            url,
            headers: Vec::new(),
            body: None,
            repeat_count: 1,
            interval_ms: 0,
            concurrency: 1,
        }
    }

    pub fn with_repeat(mut self, count: u32, interval_ms: u64) -> Self {
        self.repeat_count = count;
        self.interval_ms = interval_ms;
        self
    }

    pub fn with_concurrency(mut self, concurrency: u32) -> Self {
        self.concurrency = concurrency.max(1);
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComposeRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Default for ComposeRequest {
    fn default() -> Self {
        Self {
            method: "GET".to_string(),
            url: "https://".to_string(),
            headers: Vec::new(),
            body: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_repeat_request() {
        let req = RepeatRequest::new_single("GET".to_string(), "https://example.com".to_string())
            .with_repeat(3, 100);
        assert_eq!(req.repeat_count, 3);
        assert_eq!(req.interval_ms, 100);
    }

    #[test]
    fn test_compose_request_default() {
        let req = ComposeRequest::default();
        assert_eq!(req.method, "GET");
        assert!(req.url.starts_with("https://"));
    }
}
