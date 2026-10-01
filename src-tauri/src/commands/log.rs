//! Frontend log forwarding.
//!
//! The webview only forwards uncaught exceptions and unhandled promise
//! rejections (never ordinary `console.log` output). Messages land in the
//! daily rolling file under the `qianlier_frontend` target.

/// Keep a single forwarded message bounded so a runaway error page cannot
/// fill the log file.
const MAX_FRONTEND_MESSAGE: usize = 8192;

fn truncate_message(message: &str) -> &str {
    if message.len() <= MAX_FRONTEND_MESSAGE {
        return message;
    }
    let mut end = MAX_FRONTEND_MESSAGE;
    while !message.is_char_boundary(end) {
        end -= 1;
    }
    &message[..end]
}

#[tauri::command]
pub async fn write_frontend_log(
    level: String,
    message: String,
    source: Option<String>,
) -> Result<(), String> {
    let original_len = message.len();
    let message = truncate_message(&message);
    let truncated = message.len() != original_len;
    let source = source.as_deref().unwrap_or("webview");
    match level.to_ascii_lowercase().as_str() {
        "error" => tracing::error!(
            target: "qianlier_frontend",
            %source,
            truncated,
            "{message}"
        ),
        "warn" | "warning" => tracing::warn!(
            target: "qianlier_frontend",
            %source,
            truncated,
            "{message}"
        ),
        "info" => tracing::info!(
            target: "qianlier_frontend",
            %source,
            truncated,
            "{message}"
        ),
        _ => tracing::warn!(
            target: "qianlier_frontend",
            %source,
            %level,
            truncated,
            "{message}"
        ),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_message_is_unchanged() {
        let message = "ordinary error";
        assert_eq!(truncate_message(message), message);
    }

    #[test]
    fn long_ascii_message_is_bounded() {
        let message = "x".repeat(MAX_FRONTEND_MESSAGE * 2);
        assert_eq!(truncate_message(&message).len(), MAX_FRONTEND_MESSAGE);
    }

    #[test]
    fn truncation_lands_on_a_char_boundary() {
        // Each emoji is 4 bytes; the cap is not a multiple of 4, so a naive
        // cut would slice through a character.
        let message = "😀".repeat(MAX_FRONTEND_MESSAGE / 4 + 100);
        let truncated = truncate_message(&message);
        assert!(truncated.len() <= MAX_FRONTEND_MESSAGE);
        assert!(truncated.chars().all(|c| c == '😀'));
    }
}
