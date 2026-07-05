use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryPair {
    pub name: String,
    pub value: String,
}

pub fn parse_query_string(query: &str) -> Vec<QueryPair> {
    query
        .split('&')
        .filter_map(|p| {
            let p = p.trim();
            if p.is_empty() {
                return None;
            }
            if let Some(eq) = p.find('=') {
                let name = urlencoding(&p[..eq]);
                let value = urlencoding(&p[eq + 1..]);
                Some(QueryPair { name, value })
            } else {
                Some(QueryPair {
                    name: urlencoding(p),
                    value: String::new(),
                })
            }
        })
        .collect()
}

pub fn parse_urlencoded(body: &str) -> Vec<QueryPair> {
    parse_query_string(body)
}

fn urlencoding(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(decoded) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                result.push(decoded as char);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            result.push(' ');
        } else {
            result.push(bytes[i] as char);
        }
        i += 1;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_query_string() {
        let pairs = parse_query_string("name=Alice&age=30&city=NYC");
        assert_eq!(pairs.len(), 3);
        assert_eq!(pairs[0].name, "name");
        assert_eq!(pairs[0].value, "Alice");
    }

    #[test]
    fn test_urlencoding_plus() {
        assert_eq!(urlencoding("hello+world"), "hello world");
    }

    #[test]
    fn test_urlencoding_percent() {
        assert_eq!(urlencoding("hello%20world"), "hello world");
    }

    #[test]
    fn test_parse_urlencoded() {
        let pairs = parse_urlencoded("user=root&pass=1234");
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[1].name, "pass");
        assert_eq!(pairs[1].value, "1234");
    }
}
