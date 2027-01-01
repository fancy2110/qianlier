mod graphql;
mod json;
pub(crate) mod representation;

pub(crate) use graphql::operation as graphql_operation;
pub(crate) use json::parse_json;

use base64::{Engine, engine::general_purpose::STANDARD};
use proxy::{BodyContent, BodyRecord};
use serde_json::Value;
use std::fmt::Write;

pub const LIMIT: usize = 2 * 1024 * 1024;
pub(crate) const PAGE: usize = 100;
const MAX_NODES: usize = 200_000;
const MAX_MATCHES: usize = 1_000;

#[derive(Default)]
pub struct Page {
    pub text: String,
    pub headers: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)>,
    pub caption: Option<String>,
    pub partial: bool,
    pub notice: Option<(&'static str, &'static str)>,
    pub previous: Option<String>,
    pub code: bool,
    pub nodes: Vec<(String, String)>,
    pub more: bool,
    pub image: Option<std::sync::Arc<gpui_kit::RenderImage>>,
    pub highlights: Vec<std::ops::Range<usize>>,
    /// Logical line (one-based) and byte within the full line, before excerpting.
    pub match_lines: Vec<(usize, usize)>,
    pub offer_hex: bool,
    pub searching: bool,
    pub hits: usize,
    pub limited: bool,
    pub error: Option<String>,
}

/// Size of stored payload data before cloning or decoding it. Base64 uses
/// STANDARD padding. This estimate is for admission only, not validation.
pub(crate) fn stored_len(body: &BodyRecord) -> usize {
    match &body.content {
        BodyContent::Text(v) => v.len(),
        BodyContent::Binary(v) => v.len(),
        BodyContent::Base64(v) => {
            let padding = usize::from(v.ends_with('=')) + usize::from(v.ends_with("=="));
            (v.len() / 4 * 3).saturating_sub(padding)
        }
        BodyContent::Empty => 0,
    }
}

pub fn bytes(body: &BodyRecord) -> Result<Vec<u8>, String> {
    match &body.content {
        BodyContent::Text(v) => Ok(v.as_bytes().to_vec()),
        BodyContent::Binary(v) => Ok(v.clone()),
        BodyContent::Base64(v) => STANDARD.decode(v).map_err(|e| e.to_string()),
        BodyContent::Empty => Ok(vec![]),
    }
}

/// Larger custom capture limits must not force an unbounded hex string.
/// A Base64 prefix ends at a complete quartet, then trims any extra byte.
pub(crate) fn hex_prefix(body: &BodyRecord) -> Option<Vec<u8>> {
    match &body.content {
        BodyContent::Text(text) => Some(text.as_bytes().get(..LIMIT)?.to_vec()),
        BodyContent::Binary(bytes) => Some(bytes.get(..LIMIT)?.to_vec()),
        BodyContent::Base64(data) => {
            let mut bytes = STANDARD
                .decode(data.as_bytes().get(..LIMIT.div_ceil(3) * 4)?)
                .ok()?;
            bytes.truncate(LIMIT);
            Some(bytes)
        }
        BodyContent::Empty => None,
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
pub fn ws_page(record: &proxy::TrafficRecord, number: usize, locale: crate::Locale) -> Page {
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
    if frames.is_empty() {
        page.text = super::inspector::ws_selection::empty_page_message(
            super::inspector::ws_selection::kind_for_record(record),
            locale,
        )
        .to_string();
        return page;
    }
    page.text = format!(
        "{} {}\n",
        locale.text("Recorded WebSocket frames:", "已记录 WebSocket 帧："),
        frames.len()
    );
    for frame in frames.iter().skip(start).take(PAGE) {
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
        let line = super::inspector::ws_selection::frame_line(
            frame.sequence,
            frame.from_client,
            &frame.opcode_label,
            frame.payload_len,
        );
        page.text.push_str(line.trim_end());
        page.text.push_str(suffix);
        page.text.push('\n');
        if !payload.is_empty() {
            page.text.push_str(payload.trim_end());
            page.text.push('\n');
        }
    }
    page
}

fn visit(
    value: &Value,
    path: &mut String,
    query: &str,
    start: usize,
    page: &mut Page,
) -> Result<(), String> {
    let children: Box<dyn Iterator<Item = (String, &Value)> + '_> = match value {
        Value::Object(m) if !m.is_empty() => Box::new(m.iter().map(|(k, v)| (k.clone(), v))),
        Value::Array(a) if !a.is_empty() => {
            Box::new(a.iter().enumerate().map(|(i, v)| (i.to_string(), v)))
        }
        _ => {
            if query.is_empty() {
                page.text = value.to_string();
            }
            return Ok(());
        }
    };
    for (key, child) in children {
        if page.limited || (query.is_empty() && page.more) {
            break;
        }
        let saved = path.len();
        path.push('/');
        path.push_str(&key.replace('~', "~0").replace('/', "~1"));
        if path.len() > 8192 {
            return Err("JSON Pointer > 8192 B · Raw".into());
        }
        // The legacy tree searches "array N" and "object N". Keep compact
        // labels searchable too, and show the spelling that matched.
        let container = |kind: &str, len: usize, compact: String| {
            if !query.is_empty() {
                let description = format!("{kind} {len}");
                if description.contains(query) {
                    return description;
                }
            }
            compact
        };
        let (summary, branch) = match child {
            Value::Array(a) => (container("array", a.len(), format!("[{}]", a.len())), true),
            Value::Object(o) => (
                container("object", o.len(), format!("{{{}}}", o.len())),
                true,
            ),
            _ => (child.to_string(), false),
        };
        if query.is_empty()
            || key.to_lowercase().contains(query)
            || child
                .as_str()
                .unwrap_or(&summary)
                .to_lowercase()
                .contains(query)
        {
            if !query.is_empty() && page.hits == MAX_MATCHES {
                page.limited = true;
                break;
            }
            if page.hits >= start {
                if page.nodes.len() == PAGE {
                    page.more = true;
                } else {
                    let prefix = if branch { "▸" } else { "·" };
                    let mut preview = summary;
                    if let Some((end, _)) = preview.char_indices().nth(300) {
                        preview.truncate(end);
                        preview.push('…');
                    }
                    page.nodes
                        .push((path.clone(), format!("{prefix} {path}   {preview}")));
                }
            }
            page.hits += 1;
        }
        if branch && !query.is_empty() {
            visit(child, path, query, start, page)?;
        }
        path.truncate(saved);
    }
    Ok(())
}

fn search_text(page: &mut Page, query: &str, start: usize, hex: bool) -> Result<(), String> {
    let pattern = regex::RegexBuilder::new(&regex::escape(query))
        .case_insensitive(true)
        .build()
        .map_err(|e| e.to_string())?;
    let text = std::mem::take(&mut page.text);
    for (line_ix, line) in text.lines().enumerate() {
        for hit in pattern.find_iter(line) {
            if page.hits == MAX_MATCHES {
                page.limited = true;
                return Ok(());
            }
            if page.hits >= start {
                if page.highlights.len() == PAGE {
                    page.more = true;
                } else {
                    // One contextual row per occurrence, even on a long line.
                    let left = line.ceil_char_boundary(hit.start().saturating_sub(48));
                    // Case folding can match more UTF-8 bytes than the query.
                    // Keep each range inside one 2048-byte Inspector row.
                    let end = line.floor_char_boundary(hit.end().min(hit.start() + 1800));
                    let right = if end == hit.end() {
                        line.floor_char_boundary((end + 96).min(line.len()))
                    } else {
                        end
                    };
                    // Source line numbers belong to the fixed gutter. Hex keeps
                    // its inline row label and captured byte offsets.
                    let mut prefix = if hex {
                        format!("{}  ", line_ix + 1)
                    } else {
                        page.match_lines.push((line_ix + 1, hit.start()));
                        String::new()
                    };
                    if left > 0 {
                        prefix.push('…');
                    }
                    let offset = prefix.len() + hit.start() - left;
                    page.highlights.push(offset..offset + end - hit.start());
                    page.text.push_str(&prefix);
                    page.text.push_str(&line[left..right]);
                    if right < line.len() {
                        page.text.push('…');
                    }
                    page.text.push('\n');
                }
            }
            page.hits += 1;
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn format_body(
    body: &BodyRecord,
    mode: usize,
    path: &str,
    query: &str,
    number: usize,
) -> Result<Page, String> {
    let bytes = bytes(body)?;
    format_bytes(
        !body.truncated && body.size == bytes.len(),
        &bytes,
        mode,
        path,
        query,
        number,
    )
}

pub(crate) fn format_bytes(
    complete: bool,
    bytes: &[u8],
    mode: usize,
    path: &str,
    query: &str,
    number: usize,
) -> Result<Page, String> {
    let mut page = Page {
        searching: !query.is_empty(),
        ..Default::default()
    };
    if query.len() > 1024 {
        return Err("Search > 1024 B".into());
    }
    let start = number.saturating_mul(PAGE);
    let allowed = complete && bytes.len() <= LIMIT;
    let raw = || String::from_utf8_lossy(bytes).into_owned();
    match mode {
        3 if !allowed => return Err("JSON unavailable · truncated or > 2 MiB".into()),
        3 => {
            let value = parse_json(bytes)?;
            let root = value.pointer(path).ok_or("Invalid JSON pointer")?;
            visit(
                root,
                &mut path.to_owned(),
                &query.to_lowercase(),
                start,
                &mut page,
            )?;
        }
        2 => page.text = hex(bytes),
        0 if allowed => {
            page.text = match parse_json(bytes) {
                Ok(value) => pretty_json(&value).unwrap_or_else(|e| {
                    page.error = Some(format!("{e} · Raw"));
                    raw()
                }),
                Err(e) => {
                    if bytes
                        .iter()
                        .find(|b| !b.is_ascii_whitespace())
                        .is_some_and(|b| matches!(b, b'[' | b'{'))
                    {
                        page.error = Some(format!("{e} · Raw"));
                    }
                    raw()
                }
            }
        }
        _ => page.text = raw(),
    }
    if mode != 3 && page.searching {
        search_text(&mut page, query, start, mode == 2)?;
    }
    Ok(page)
}

/// Deep indentation can expand even a small JSON payload many times.
pub(crate) fn pretty_json(value: &Value) -> Result<String, String> {
    struct Output(Vec<u8>);
    impl std::io::Write for Output {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            if self.0.len() + data.len() > 4 * LIMIT {
                return Err(std::io::Error::other("Pretty > 8 MiB"));
            }
            self.0.extend_from_slice(data);
            Ok(data.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut out = Output(Vec::new());
    serde_json::to_writer_pretty(&mut out, value).map_err(|e| e.to_string())?;
    String::from_utf8(out.0).map_err(|e| e.to_string())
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
    fn real_limits_cover_entire_document_before_paging() {
        let b = BodyRecord::new_text(format!("[{}0]", "0,".repeat(199_999)), false);
        assert!(format_body(&b, 3, "", "", 0).is_err());
        let deep = BodyRecord::new_text(format!("{}0{}", "[".repeat(129), "]".repeat(129)), false);
        assert!(format_body(&deep, 3, "", "", 0).is_err());
        assert!(format_body(&b, 0, "", "", 0).unwrap().error.is_some());
        let large = BodyRecord::new_text(format!("\"{}\"", "x".repeat(LIMIT - 1)), false);
        assert!(format_body(&large, 3, "", "", 0).is_err());
        assert_eq!(
            format_body(&large, 1, "", "", 0).unwrap().text.len(),
            LIMIT + 1
        );
    }
    #[test]
    fn search_preserves_unicode_byte_offsets_paging_and_pointer_escaping() {
        let raw = BodyRecord::new_text(format!("{}文Aa文aA", "z".repeat(4095)), false);
        let results = format_body(&raw, 1, "", "aa", 0).unwrap();
        assert_eq!(results.hits, 2);
        let found = results
            .text
            .lines()
            .zip(results.highlights)
            .map(|(line, range)| &line[range])
            .collect::<Vec<_>>();
        assert_eq!(found, ["Aa", "aA"]);
        let json = BodyRecord::new_text(
            serde_json::json!({"a/b~1":vec!["文";101]}).to_string(),
            false,
        );
        let first = format_body(&json, 3, "", "文", 0).unwrap();
        assert_eq!((first.hits, first.nodes.len()), (101, 100));
        assert_eq!(
            format_body(&json, 3, "", "文", 1).unwrap().nodes[0].0,
            "/a~1b~01/100"
        );
        assert_eq!(
            format_body(&json, 3, "", "b~1", 0).unwrap().nodes[0].0,
            "/a~1b~01"
        );
        let near = BodyRecord::new_text(format!("[{}0]", "0,".repeat(199_998)), false);
        assert_eq!(format_body(&near, 3, "", "", 0).unwrap().nodes.len(), 100);
        let deep = BodyRecord::new_text(
            format!(
                "{}{}{}",
                "[".repeat(100),
                r#"{"deep":"hit"}"#,
                "]".repeat(100)
            ),
            false,
        );
        assert!(
            format_body(&deep, 3, "", "hit", 0).unwrap().nodes[0]
                .0
                .ends_with("/deep")
        );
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
        let page = ws_page(&record, 0, crate::Locale::En);
        assert!(!page.more);
        assert!(page.text.contains("S → C  Text  6000 B …"));
        assert_eq!(page.text.matches('文').count(), 1365);
    }

    #[test]
    fn shell_quotes() {
        assert_eq!(quote("it's"), "'it'\\''s'");
    }
}
