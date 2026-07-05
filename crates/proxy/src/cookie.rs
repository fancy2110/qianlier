use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CookieEntry {
    pub name: String,
    pub value: String,
    pub domain: Option<String>,
    pub path: Option<String>,
    pub expires: Option<String>,
    pub max_age: Option<i64>,
    pub http_only: bool,
    pub secure: bool,
    pub same_site: Option<String>,
}

pub fn parse_set_cookie(header_value: &str) -> Vec<CookieEntry> {
    header_value
        .split(';')
        .fold(Vec::new(), |mut cookies, part| {
            let trimmed = part.trim();
            if let Some(eq_pos) = trimmed.find('=') {
                let key = trimmed[..eq_pos].trim();
                let val = trimmed[eq_pos + 1..].trim();
                let key_lower = key.to_lowercase();
                if cookies.is_empty() {
                    cookies.push(CookieEntry {
                        name: key.to_string(),
                        value: val.to_string(),
                        domain: None,
                        path: None,
                        expires: None,
                        max_age: None,
                        http_only: false,
                        secure: false,
                        same_site: None,
                    });
                } else if key_lower == "domain" {
                    cookies.last_mut().unwrap().domain = Some(val.to_string());
                } else if key_lower == "path" {
                    cookies.last_mut().unwrap().path = Some(val.to_string());
                } else if key_lower == "expires" {
                    cookies.last_mut().unwrap().expires = Some(val.to_string());
                } else if key_lower == "max-age" {
                    cookies.last_mut().unwrap().max_age = val.parse().ok();
                }
            } else {
                let attr_lower = trimmed.to_lowercase();
                if let Some(last) = cookies.last_mut() {
                    if attr_lower == "httponly" {
                        last.http_only = true;
                    } else if attr_lower == "secure" {
                        last.secure = true;
                    } else if attr_lower.starts_with("samesite") {
                        last.same_site = Some(trimmed.to_string());
                    }
                }
            }
            cookies
        })
}

pub fn parse_cookie_header(header_value: &str) -> Vec<(String, String)> {
    header_value
        .split(';')
        .filter_map(|p| {
            let p = p.trim();
            p.find('=')
                .map(|eq| (p[..eq].trim().to_string(), p[eq + 1..].trim().to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_set_cookie_simple() {
        let cookies = parse_set_cookie("session=abc123; Path=/; HttpOnly; Secure");
        assert_eq!(cookies.len(), 1);
        assert_eq!(cookies[0].name, "session");
        assert_eq!(cookies[0].value, "abc123");
        assert_eq!(cookies[0].path.as_deref(), Some("/"));
        assert!(cookies[0].http_only);
        assert!(cookies[0].secure);
    }

    #[test]
    fn test_parse_cookie_header() {
        let pairs = parse_cookie_header("foo=bar; baz=qux");
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0], ("foo".to_string(), "bar".to_string()));
        assert_eq!(pairs[1], ("baz".to_string(), "qux".to_string()));
    }
}
