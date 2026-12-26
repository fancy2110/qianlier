use super::*;
use body::representation::{self, Failure, Headers};
use std::borrow::Cow;

fn message(error: Failure, locale: Locale) -> &'static str {
    match error {
        Failure::Unsupported => locale.text(
            "Unsupported Content-Encoding. Use Hex.",
            "不支持此内容编码，请查看 Hex。",
        ),
        Failure::TooManyCodings => locale.text(
            "More than three content encodings. Use Hex.",
            "内容编码超过三层，请查看 Hex。",
        ),
        Failure::Corrupt => locale.text(
            "Decompression failed. Check the captured bytes in Hex.",
            "解压失败，请在 Hex 中检查采集字节。",
        ),
        Failure::Limit => locale.text(
            "Preview exceeds 2 MiB. Use Hex.",
            "预览超过 2 MiB，请查看 Hex。",
        ),
        Failure::Charset => locale.text(
            "Invalid or unsupported charset. Use Hex.",
            "字符集不支持或字节无效，请查看 Hex。",
        ),
        Failure::Binary => locale.text(
            "Binary body or invalid text. Use Hex.",
            "二进制正文或文本编码无效，请查看 Hex。",
        ),
    }
}

fn xml(source: &str) -> Option<String> {
    use quick_xml::{Reader, Writer, events::Event};
    let mut reader = Reader::from_str(source);
    let mut writer = Writer::new_with_indent(Vec::new(), b' ', 2);
    let mut roots = 0;
    let mut depth = 0usize;
    for _ in 0..65_536 {
        let event = reader.read_event().ok()?;
        match event {
            Event::DocType(_) => return None,
            Event::Start(_) | Event::Empty(_) => {
                if depth == 0 {
                    roots += 1;
                }
                if matches!(event, Event::Start(_)) {
                    depth += 1;
                }
            }
            Event::End(_) => depth = depth.checked_sub(1)?,
            Event::Eof if depth == 0 && roots == 1 => {
                return String::from_utf8(writer.into_inner()).ok();
            }
            Event::Eof => return None,
            _ => {}
        }
        if depth > 64 || writer.get_ref().len() > body::LIMIT {
            return None;
        }
        writer.write_event(event).ok()?;
    }
    None
}

fn form(source: &str) -> Option<String> {
    use std::fmt::Write;
    let mut output = String::new();
    for (ix, (name, value)) in form_urlencoded::parse(source.as_bytes()).enumerate() {
        if ix >= 16_384 || name.contains('\u{fffd}') || value.contains('\u{fffd}') {
            return None;
        }
        writeln!(&mut output, "{name:?} = {value:?}").ok()?;
        if output.len() > body::LIMIT {
            return None;
        }
    }
    Some(output)
}

pub(super) fn clipboard(
    record: &TrafficRecord,
    request: bool,
    kind: usize,
    locale: Locale,
) -> Result<String, String> {
    let r = record.as_proxy().ok_or("Session expired")?;
    let (headers, body, mime) = if request {
        (
            &r.request.headers,
            r.request.body.as_ref(),
            r.request.content_type.as_deref(),
        )
    } else {
        let res = r.response.as_ref().ok_or("No response")?;
        (&res.headers, res.body.as_ref(), res.content_type.as_deref())
    };
    if kind == 0 {
        return Ok(headers
            .iter()
            .flat_map(|(k, vs)| vs.iter().map(move |v| format!("{k}: {v}")))
            .collect::<Vec<_>>()
            .join("\r\n"));
    }
    let body = body.ok_or("No body")?;
    if kind == 2 {
        return Ok(body::hex(
            &body::bytes(body).map_err(|_| message(Failure::Binary, locale))?,
        ));
    }
    copied(headers, mime, body, locale)
}

pub(super) fn copied(
    headers: &Headers,
    mime: Option<&str>,
    body: &proxy::BodyRecord,
    locale: Locale,
) -> Result<String, String> {
    if body::stored_len(body) > body::LIMIT {
        return Err(message(Failure::Limit, locale).into());
    }
    let bytes = body::bytes(body).map_err(|_| message(Failure::Binary, locale))?;
    let bytes =
        representation::decode(headers, &bytes, !body.truncated && body.size == bytes.len())
            .map_err(|e| message(e, locale))?;
    representation::text(representation::content_type(headers, mime), &bytes)
        .map(Cow::into_owned)
        .map_err(|e| message(e, locale).to_owned())
}

pub(super) struct Format<'a> {
    pub mode: usize,
    pub path: &'a str,
    pub query: &'a str,
    pub page: usize,
    pub locale: Locale,
}

impl Format<'_> {
    pub(super) fn render(
        &self,
        headers: &Headers,
        mime: Option<&str>,
        data: &proxy::BodyRecord,
    ) -> body::Page {
        let locale = self.locale;
        let stored = body::stored_len(data);
        let mut label = size_label(data, stored, locale);
        let mut page = body::Page::default();
        if stored > body::LIMIT {
            if self.mode == 2 {
                if let Some(prefix) = body::hex_prefix(data) {
                    page = self.format(false, &prefix, 2);
                    page.error = Some(
                        locale
                            .text(
                                "Hex and search show the first 2 MiB. Copy is unavailable.",
                                "Hex 和搜索仅显示前 2 MiB，已禁用复制。",
                            )
                            .into(),
                    );
                } else {
                    page.error = Some(
                        locale
                            .text("Invalid stored body encoding", "存储的正文编码损坏")
                            .into(),
                    );
                }
            } else {
                page.error = Some(message(Failure::Limit, locale).into());
            }
        } else if let Ok(bytes) = body::bytes(data) {
            let complete = !data.truncated && data.size == bytes.len();
            let kind = representation::content_type(headers, mime);
            if bytes.is_empty() {
                page.notice = Some((
                    locale.text("Body", "正文"),
                    if complete {
                        locale.text("Empty body", "正文为空")
                    } else {
                        locale.text("No bytes retained", "未保留正文字节")
                    },
                ));
            } else if self.mode == 2 {
                page = self.format(complete, &bytes, 2);
            } else {
                match representation::decode(headers, &bytes, complete) {
                    Ok(decoded) => {
                        if matches!(decoded, Cow::Owned(_)) {
                            label.push_str(&format!(
                                " · {} {} B",
                                locale.text("Decoded", "解压后"),
                                decoded.len()
                            ));
                        }
                        if decoded.is_empty() {
                            page.notice = Some((
                                locale.text("Body", "正文"),
                                locale.text("Empty decoded body", "解压后正文为空"),
                            ));
                        } else {
                            page = self.decoded(kind, &decoded, complete, &mut label);
                        }
                    }
                    Err(Failure::Corrupt) if !complete => {
                        page.error = Some(
                            locale
                                .text(
                                    "Truncated compressed body. Use Hex.",
                                    "压缩正文已截断，请查看 Hex。",
                                )
                                .into(),
                        )
                    }
                    Err(error) => page.error = Some(message(error, locale).into()),
                }
            }
        } else {
            page.error = Some(
                locale
                    .text("Invalid stored body encoding", "存储的正文编码损坏")
                    .into(),
            );
        }
        if self.mode == 2 {
            label = format!("{} · {label}", locale.text("Captured bytes", "采集字节"));
        } else if self.mode == 1 {
            label = format!("{} · {label}", locale.text("Source", "原文"));
        }
        page.offer_hex |= self.mode != 2
            && stored > 0
            && (page.error.is_some() || data.truncated || data.size != stored);
        // Keep interface metadata out of byte offsets, search and source line numbers.
        let kind = representation::content_type(headers, mime)
            .split(';')
            .next()
            .unwrap_or_default()
            .trim();
        if !kind.is_empty() && !label.contains(kind) {
            label.push_str(" · ");
            label.push_str(kind);
        }
        page.partial = data.truncated || data.size > stored;
        page.caption = Some(label);
        page
    }

    fn format(&self, complete: bool, bytes: &[u8], mode: usize) -> body::Page {
        body::format_bytes(complete, bytes, mode, self.path, self.query, self.page).unwrap_or_else(
            |error| body::Page {
                error: Some(if self.locale == Locale::ZhCn {
                    format!("无法按所选格式解析，请切换 Raw 或 Hex。{error}")
                } else {
                    error
                }),
                ..Default::default()
            },
        )
    }

    fn decoded(&self, kind: &str, bytes: &[u8], complete: bool, label: &mut String) -> body::Page {
        let locale = self.locale;
        let mime = kind
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let mut page = body::Page::default();
        if self.mode == 0
            && let Ok(format) = image::guess_format(bytes)
            && matches!(
                format,
                image::ImageFormat::Png
                    | image::ImageFormat::Gif
                    | image::ImageFormat::WebP
                    | image::ImageFormat::Jpeg
                    | image::ImageFormat::Bmp
                    | image::ImageFormat::Ico
            )
        {
            let detected = format.to_mime_type();
            if complete {
                page.image = image_preview(bytes, detected);
            }
            if let Some(image) = &page.image {
                let size = image.size(0);
                *label = format!(
                    "{detected} · {} × {} · {label}",
                    size.width.0, size.height.0
                );
            } else {
                page.error = Some(
                    locale
                        .text(
                            "Image is incomplete, unsupported or exceeds preview limits. Use Hex.",
                            "图片不完整、格式不支持或超出预览限制，请查看 Hex。",
                        )
                        .into(),
                );
            }
            return page;
        }
        let source = match representation::text(kind, bytes) {
            Ok(source) => source,
            Err(error) => {
                page.offer_hex = true;
                page.error = Some(message(error, locale).into());
                return page;
            }
        };
        let trimmed = source.trim_start();
        let svg = mime == "image/svg+xml"
            || trimmed.starts_with("<svg")
            || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"));
        let markup = trimmed.starts_with('<') || mime.ends_with("xml") || mime == "text/html";
        let code = markup
            || mime.contains("javascript")
            || mime.contains("ecmascript")
            || mime.contains("typescript")
            || matches!(
                mime.as_str(),
                "text/css" | "application/graphql" | "application/sql"
            );
        let json = mime.ends_with("/json")
            || mime.ends_with("+json")
            || (!code && trimmed.starts_with(['{', '[']));
        let pretty = self.mode == 0 && complete;
        let mut format_warning = None;
        let mut display = None;
        if pretty && !source.is_empty() {
            if svg {
                page.image = media::svg(&source);
                if page.image.is_none() {
                    format_warning = Some(locale.text(
                        "SVG not rendered. Showing source only.",
                        "无法安全渲染此 SVG，仅显示源码。",
                    ));
                }
                *label = format!("SVG · {label}");
            } else if mime.starts_with("image/") {
                format_warning = Some(locale.text(
                    "Unrecognized image. Showing text.",
                    "无法识别图片，按文本显示。",
                ));
            }
            if markup
                && mime != "text/html"
                && (mime.ends_with("xml") || svg || trimmed.starts_with("<?xml"))
            {
                display = xml(&source);
                if display.is_none() {
                    format_warning = Some(locale.text(
                        "XML formatting unavailable. Showing source.",
                        "无法格式化 XML，显示源码。",
                    ));
                }
            } else if mime == "application/x-www-form-urlencoded" {
                display = form(&source);
                if display.is_none() {
                    format_warning = Some(locale.text(
                        "Cannot decode form. Showing source.",
                        "无法解析表单，显示原文。",
                    ));
                }
            }
        }
        let mode = if self.mode == 0 && !json {
            1
        } else {
            self.mode
        };
        let mut result = self.format(
            complete,
            display.as_deref().unwrap_or(&source).as_bytes(),
            mode,
        );
        result.code = code && !result.searching;
        result.image = page.image;
        if let Some(warning) = format_warning {
            result.error = Some(warning.into())
        }
        if pretty && json && result.error.is_some() {
            result.error = Some(
                locale
                    .text(
                        "Cannot format JSON. Showing source.",
                        "无法格式化 JSON，显示原文。",
                    )
                    .into(),
            )
        }
        result
    }
}
