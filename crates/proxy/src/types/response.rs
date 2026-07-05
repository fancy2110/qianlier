use std::collections::HashMap;

use super::body::ProxyBody;

/// Protocol-agnostic response
#[derive(Debug, Clone)]
pub struct ProxyResponse {
    pub status_code: u16,
    pub status_text: String,
    pub headers: HashMap<String, Vec<String>>,
    pub body: Option<ProxyBody>,
}

impl ProxyResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status_code)
    }
}
