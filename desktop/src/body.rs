use base64::{Engine, engine::general_purpose::STANDARD};
use proxy::{BodyContent, BodyRecord};
use serde_json::Value;
use std::fmt::Write;

pub const LIMIT: usize = 2 * 1024 * 1024;
const PAGE: usize = 100;

#[derive(Default)]
pub struct Page {
    pub text: String,
    pub nodes: Vec<(String, String)>,
    pub more: bool,
    pub error: Option<String>,
}

pub fn bytes(body: &BodyRecord) -> Result<Vec<u8>, String> {
    match &body.content {
        BodyContent::Text(v) => Ok(v.as_bytes().to_vec()),
        BodyContent::Binary(v) => Ok(v.clone()),
        BodyContent::Base64(v) => STANDARD.decode(v).map_err(|e| e.to_string()),
        BodyContent::Empty => Ok(vec![]),
    }
}

pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (i, row) in bytes.chunks(16).enumerate() {
        let digits = row
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ");
        let text: String = row
            .iter()
            .map(|&b| if b.is_ascii_graphic() { b as char } else { '.' })
            .collect();
        if writeln!(out, "{:08x}  {digits:47}  {text}", i * 16).is_err() {
            break;
        }
    }
    out
}

/// Display stored frames in connection order. Only materialize the visible page.
pub fn ws_page(record: &proxy::TrafficRecord, number: usize) -> Page {
    let frames = if record.ws_frames.is_empty() {
        record.ws_frame.as_slice()
    } else {
        &record.ws_frames
    };
    let start = number.saturating_mul(PAGE);
    let mut page = Page {
        more: frames.len() > start.saturating_add(PAGE),
        ..Default::default()
    };
    for frame in frames.iter().skip(start).take(PAGE) {
        let direction = if frame.from_client {
            "C → S"
        } else {
            "S → C"
        };
        let (payload, shown) = if frame.opcode == 1 {
            let text = &frame.payload_preview;
            let end = text.floor_char_boundary(4096);
            (format!("{:?}", &text[..end]), end)
        } else {
            let n = frame.payload_bytes.len().min(256);
            (hex(&frame.payload_bytes[..n]), n)
        };
        let suffix = if (shown as u64) < frame.payload_len {
            " …"
        } else {
            ""
        };
        page.text.push_str(&format!(
            "#{}  {direction}  {}  {} B{suffix}\n",
            frame.sequence, frame.opcode_label, frame.payload_len
        ));
        if !payload.is_empty() {
            page.text.push_str(payload.trim_end());
            page.text.push('\n');
        }
    }
    page
}

fn visit(value: &Value, path: &str, query: &str, skip: &mut usize, page: &mut Page, depth: usize) {
    if depth > 64 {
        page.error = Some("JSON depth > 64".into());
        return;
    }
    let children: Box<dyn Iterator<Item = (String, &Value)> + '_> = match value {
        Value::Object(m) => Box::new(m.iter().map(|(k, v)| (k.clone(), v))),
        Value::Array(a) => Box::new(a.iter().enumerate().map(|(i, v)| (i.to_string(), v))),
        _ => {
            page.text = value.to_string();
            return;
        }
    };
    for (key, child) in children {
        if page.more {
            return;
        }
        let pointer = format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"));
        let (summary, branch) = match child {
            Value::Array(a) => (format!("[{}]", a.len()), true),
            Value::Object(o) => (format!("{{{}}}", o.len()), true),
            _ => (child.to_string(), false),
        };
        if query.is_empty()
            || key.to_lowercase().contains(query)
            || summary.to_lowercase().contains(query)
        {
            if *skip > 0 {
                *skip -= 1
            } else if page.nodes.len() == PAGE {
                page.more = true;
                return;
            } else {
                let prefix = if branch { "▸" } else { "·" };
                page.nodes.push((
                    pointer.clone(),
                    format!(
                        "{prefix} {pointer}   {}",
                        summary.chars().take(300).collect::<String>()
                    ),
                ));
            }
        }
        if branch && !query.is_empty() {
            visit(child, &pointer, query, skip, page, depth + 1)
        }
    }
}

pub fn format_body(
    body: &BodyRecord,
    mode: usize,
    path: &str,
    query: &str,
    number: usize,
) -> Result<Page, String> {
    let mut page = Page::default();
    let bytes = bytes(body)?;
    let raw = String::from_utf8_lossy(&bytes);
    let allowed = !body.truncated && body.size <= LIMIT && bytes.len() <= LIMIT;
    match mode {
        3 if !allowed => return Err("JSON unavailable · truncated or > 2 MiB".into()),
        3 => {
            let value: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            let root = value.pointer(path).ok_or("Invalid JSON pointer")?;
            visit(
                root,
                path,
                &query.to_lowercase(),
                &mut (number * PAGE),
                &mut page,
                0,
            );
        }
        2 => page.text = hex(&bytes),
        0 if allowed => {
            page.text = serde_json::from_slice::<Value>(&bytes)
                .and_then(|v| serde_json::to_string_pretty(&v))
                .unwrap_or_else(|_| raw.into_owned())
        }
        _ => page.text = raw.into_owned(),
    }
    if mode != 3 && !query.is_empty() {
        let q = query.to_lowercase();
        page.text = page
            .text
            .lines()
            .filter(|l| l.to_lowercase().contains(&q))
            .collect::<Vec<_>>()
            .join("\n");
    }
    Ok(page)
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}
pub fn curl(record: &proxy::TrafficRecord) -> Result<String, &'static str> {
    use qianlier::commands::proxy::{
        ReplayBodyInput, ReplayRequestInput, replay_body_incomplete, replay_preview,
    };
    if replay_body_incomplete(&record.request) {
        return Err("Cannot copy cURL without a complete request body");
    }
    // Project just the target and headers. Binary data is never copied.
    let r = replay_preview(
        record,
        ReplayRequestInput {
            body: Some(ReplayBodyInput::Text {
                data: String::new(),
            }),
            ..Default::default()
        },
        0,
    )?;
    let mut parts = vec!["curl --disable --globoff -X".into(), quote(&r.method)];
    let mut headers = r.headers.into_iter().collect::<Vec<_>>();
    headers.sort_by(|a, b| a.0.cmp(&b.0));
    for (key, vals) in headers {
        for val in vals {
            let field = if val.is_empty() {
                format!("{key};")
            } else {
                format!("{key}: {val}")
            };
            parts.push(format!("-H {}", quote(&field)))
        }
    }
    if let Some(BodyRecord {
        content: BodyContent::Text(t),
        ..
    }) = &record.request.body
    {
        if t.contains('\0') {
            return Err("Invalid shell argument");
        }
        // --data-binary treats a leading @ as a local file reference.
        parts.push(format!("--data-raw {}", quote(t)))
    }
    parts.push(format!("--url {}", quote(&r.uri)));
    Ok(parts.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pointer_paging_and_guard() {
        let mut b = BodyRecord::new_text(
            serde_json::json!({"a/b~":(0..101).collect::<Vec<_>>()}).to_string(),
            false,
        );
        let p = format_body(&b, 3, "/a~1b~0", "", 0).unwrap();
        assert!(p.more);
        assert_eq!(p.nodes.len(), 100);
        assert_eq!(format_body(&b, 3, "/a~1b~0", "", 1).unwrap().nodes.len(), 1);
        assert_eq!(
            format_body(&b, 3, "", "100", 0).unwrap().nodes[0].0,
            "/a~1b~0/100"
        );
        b.truncated = true;
        assert!(format_body(&b, 3, "", "", 0).is_err());
        b.truncated = false;
        b.size = LIMIT + 1;
        assert!(format_body(&b, 3, "", "", 0).is_err());
        assert!(format_body(&b, 1, "", "", 0).is_ok());
    }
    #[test]
    fn legacy_single_ws_preview_respects_utf8_boundaries() {
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        let mut frame = proxy::websocket::WsFrame::empty(false);
        frame.opcode = 1;
        frame.opcode_label = "Text".into();
        frame.payload_preview = "文".repeat(2000);
        frame.payload_len = frame.payload_preview.len() as u64;
        record.ws_frame = Some(frame);
        record.ws_frames.clear();
        let page = ws_page(&record, 0);
        assert!(!page.more);
        assert!(page.text.contains("S → C  Text  6000 B …"));
        assert_eq!(page.text.matches('文').count(), 1365);
    }

    #[test]
    fn shell_quotes() {
        assert_eq!(quote("it's"), "'it'\\''s'");
    }
}
