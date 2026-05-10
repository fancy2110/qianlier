use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct FormField {
    pub name: String,
    pub value: String,
}

pub fn parse_urlencoded(body: &[u8]) -> Vec<FormField> {
    let s = String::from_utf8_lossy(body);
    s.split('&')
        .filter(|p| !p.is_empty())
        .filter_map(|p| {
            let mut kv = p.splitn(2, '=');
            let name = percent_decode(kv.next().unwrap_or(""));
            let value = percent_decode(kv.next().unwrap_or(""));
            Some(FormField { name, value })
        })
        .collect()
}

pub fn parse_multipart(body: &[u8], boundary: &str) -> Vec<FormField> {
    let boundary_delim = format!("--{}", boundary);
    let end_delim = format!("--{}--", boundary);

    let text = String::from_utf8_lossy(body);
    let parts: Vec<&str> = text
        .split(&boundary_delim)
        .filter(|p| !p.is_empty() && !p.trim().is_empty() && !p.contains(&end_delim))
        .collect();

    parts
        .iter()
        .filter_map(|part| {
            let part = part.trim();
            if let Some(header_end) = part.find("\r\n\r\n") {
                let headers = &part[..header_end];
                let content = &part[header_end + 4..];
                let content = content.trim_end_matches("\r\n");

                let name = headers
                    .lines()
                    .find(|l| l.to_lowercase().contains("content-disposition"))
                    .and_then(|l| {
                        l.split(';')
                            .find(|p| p.trim().to_lowercase().starts_with("name="))
                            .map(|p| {
                                p.trim()
                                    .strip_prefix("name=")
                                    .unwrap_or("")
                                    .trim_matches('"')
                                    .to_string()
                            })
                    })
                    .unwrap_or_default();

                if name.is_empty() {
                    return None;
                }
                Some(FormField {
                    name,
                    value: content.trim().to_string(),
                })
            } else {
                None
            }
        })
        .collect()
}

fn percent_decode(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut chars = s.bytes();
    while let Some(b) = chars.next() {
        if b == b'%' {
            let hi = chars.next().unwrap_or(b'0');
            let lo = chars.next().unwrap_or(b'0');
            if let Ok(byte) = u8::from_str_radix(
                &format!("{}{}", hi as char, lo as char),
                16,
            ) {
                result.push(byte as char);
            } else {
                result.push('%');
                result.push(hi as char);
                result.push(lo as char);
            }
        } else if b == b'+' {
            result.push(' ');
        } else {
            result.push(b as char);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_urlencoded() {
        let fields = parse_urlencoded(b"name=John&email=john%40example.com");
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].name, "name");
        assert_eq!(fields[0].value, "John");
        assert_eq!(fields[1].name, "email");
        assert_eq!(fields[1].value, "john@example.com");
    }

    #[test]
    fn test_parse_multipart() {
        let body = b"--boundary\r\n\
Content-Disposition: form-data; name=\"username\"\r\n\r\n\
alice\r\n\
--boundary\r\n\
Content-Disposition: form-data; name=\"file\"; filename=\"test.txt\"\r\n\r\n\
hello world\r\n\
--boundary--";
        let fields = parse_multipart(body, "boundary");
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].name, "username");
        assert_eq!(fields[0].value, "alice");
        assert_eq!(fields[1].name, "file");
        assert_eq!(fields[1].value, "hello world");
    }

    #[test]
    fn test_percent_decode_plus() {
        assert_eq!(percent_decode("hello+world"), "hello world");
    }

    #[test]
    fn test_percent_decode() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("%41"), "A");
    }
}
