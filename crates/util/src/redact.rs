/// Whether a given environment variable name should have its value redacted
pub fn should_redact(env_var_name: &str) -> bool {
    const REDACTED_SUFFIXES: &[&str] = &[
        "KEY",
        "TOKEN",
        "PASSWORD",
        "SECRET",
        "PASS",
        "CREDENTIALS",
        "LICENSE",
    ];
    REDACTED_SUFFIXES
        .iter()
        .any(|suffix| env_var_name.ends_with(suffix))
}

/// Redact sensitive HTTP header values, preserving a short prefix for context.
/// Sensitive headers: authorization, cookie, set-cookie, password, token, secret.
/// Strategy: keep first 4 chars + "..." (e.g. "Bearer eyJh...").
pub fn redact_header(key: &str, value: &str) -> String {
    if !is_sensitive_header(key) {
        return value.to_string();
    }
    if value.len() <= 4 {
        return format!("{}...", value);
    }
    format!("{}...", &value[..4])
}

fn is_sensitive_header(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "authorization"
            | "cookie"
            | "set-cookie"
            | "password"
            | "token"
            | "secret"
            | "x-api-key"
            | "api-key"
            | "proxy-authorization"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_redact_sensitive_header() {
        let result = redact_header(
            "Authorization",
            "Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9",
        );
        assert_eq!(result, "Bear...");
    }

    #[test]
    fn test_no_redact_normal_header() {
        let result = redact_header("Content-Type", "application/json");
        assert_eq!(result, "application/json");
    }

    #[test]
    fn test_redact_short_value() {
        let result = redact_header("token", "abc");
        assert_eq!(result, "abc...");
    }

    #[test]
    fn test_redact_cookie() {
        let result = redact_header("Cookie", "session_id=abc123def456");
        assert_eq!(result, "sess...");
    }

    #[test]
    fn test_redact_set_cookie() {
        let result = redact_header("Set-Cookie", "session=secret_value");
        assert_eq!(result, "sess...");
    }
}
