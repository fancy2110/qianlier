use http::HeaderMap;

const NO_CACHE_HEADERS: &[&str] = &[
    "if-none-match",
    "if-modified-since",
    "cache-control",
    "pragma",
];

pub fn apply_no_caching(method: &str, headers: &mut HeaderMap) {
    if method.eq_ignore_ascii_case("GET") {
        for header in NO_CACHE_HEADERS {
            headers.remove(*header);
        }
        headers.insert(
            http::header::CACHE_CONTROL,
            http::HeaderValue::from_static("no-cache"),
        );
        headers.insert(
            http::header::PRAGMA,
            http::HeaderValue::from_static("no-cache"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_no_caching_strips_headers() {
        let mut headers = HeaderMap::new();
        headers.insert("if-none-match", http::HeaderValue::from_static("abc"));
        headers.insert("if-modified-since", http::HeaderValue::from_static("date"));
        apply_no_caching("GET", &mut headers);
        assert!(headers.get("if-none-match").is_none());
        assert!(headers.get("cache-control").is_some());
    }

    #[test]
    fn test_no_caching_skips_post() {
        let mut headers = HeaderMap::new();
        headers.insert("if-none-match", http::HeaderValue::from_static("abc"));
        apply_no_caching("POST", &mut headers);
        assert!(headers.get("if-none-match").is_some());
    }
}
