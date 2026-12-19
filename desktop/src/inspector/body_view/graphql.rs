use super::*;
use std::sync::LazyLock;

fn json(body: &proxy::BodyRecord) -> Result<Value, String> {
    if body.truncated || body.size > body::LIMIT {
        return Err("Incomplete JSON".into());
    }
    body::parse_json(&body::bytes(body)?)
}

fn request(req: &proxy::RequestRecord) -> Result<Value, String> {
    if req.method.eq_ignore_ascii_case("GET") {
        let query = req
            .query
            .as_deref()
            .or_else(|| req.uri.split_once('?').map(|(_, q)| q))
            .ok_or("No query")?;
        if query.len() > body::LIMIT {
            return Err("Query > 2 MiB".into());
        }
        // Use the URL parser for form decoding only. No request is sent.
        let mut url =
            gpui_kit::http_client::Url::parse("about:blank").map_err(|e| e.to_string())?;
        url.set_query(Some(query));
        let mut result = serde_json::json!({});
        for (key, value) in url.query_pairs() {
            match key.as_ref() {
                "query" | "operationName" => {
                    result[key.as_ref()] = Value::String(value.into_owned())
                }
                "variables" => result["variables"] = body::parse_json(value.as_bytes())?,
                _ => {}
            }
        }
        Ok(result)
    } else {
        let data = req.body.as_ref().ok_or("No body")?;
        if req.content_type.as_deref().is_some_and(|m| {
            m.split(';')
                .next()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/graphql"))
        }) && !data.truncated
            && data.size <= body::LIMIT
        {
            let text = String::from_utf8(body::bytes(data)?).map_err(|e| e.to_string())?;
            return Ok(serde_json::json!({"query":text}));
        }
        json(data)
    }
}

fn operation(value: &Value) -> Option<String> {
    static OP: LazyLock<Result<regex::Regex, regex::Error>> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?m)^\s*(query|mutation|subscription)\b(?:\s+([_A-Za-z][_A-Za-z0-9]*))?",
        )
    });
    let query = value
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let name = value
        .get("operationName")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    if name.is_none() && query.trim().is_empty() {
        return None;
    }
    let op = (*OP)
        .as_ref()
        .ok()?
        .captures_iter(query)
        .find(|op| name.is_none() || op.get(2).map(|m| m.as_str()) == name);
    let kind = op
        .as_ref()
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
        .unwrap_or(if query.trim_start().starts_with('{') {
            "query"
        } else {
            ""
        });
    let selected = name
        .or_else(|| op.as_ref()?.get(2).map(|m| m.as_str()))
        .unwrap_or_default();
    let variables = value
        .get("variables")
        .map(|v| body::pretty_json(v).unwrap_or_else(|_| v.to_string()))
        .unwrap_or_else(|| "—".into());
    Some(format!(
        "{} {selected}\n{query}\n\nvariables\n{variables}",
        kind.to_uppercase()
    ))
}

pub(in crate::inspector) fn render(record: &proxy::TrafficRecord, locale: Locale) -> String {
    let request = request(&record.request)
        .ok()
        .and_then(|v| operation(&v))
        .unwrap_or_else(|| {
            locale
                .text(
                    "No readable GraphQL operation",
                    "未找到可读取的 GraphQL 操作",
                )
                .into()
        });
    let mut text = format!("{request}\n\n{}\n", locale.text("Response", "响应"));
    let response = match &record.response {
        None => locale.text("No response", "未收到响应"),
        Some(r) if r.body_omitted => locale.text("Body not retained", "未保留正文"),
        Some(r) if r.body.is_none() && empty_response(record, r) => {
            locale.text("Empty response", "响应为空")
        }
        Some(r) => match &r.body {
            None => locale.text("Body unavailable", "正文不可用"),
            Some(b) if b.truncated => {
                locale.text("Truncated response. Open Raw.", "响应已截断，请查看 Raw。")
            }
            Some(b) if b.size == 0 => locale.text("Empty response", "响应为空"),
            Some(b) => match json(b) {
                Err(_) => locale.text(
                    "Cannot parse response. Open Raw.",
                    "响应无法解析，请查看 Raw。",
                ),
                Ok(value) => {
                    let mut sections = Vec::new();
                    for key in ["data", "errors"] {
                        if let Some(v) = value.get(key) {
                            sections.push(format!(
                                "{key}\n{}",
                                body::pretty_json(v).unwrap_or_else(|_| v.to_string())
                            ));
                        }
                    }
                    if sections.is_empty() {
                        sections.push(value.to_string());
                    }
                    text.push_str(&sections.join("\n\n"));
                    return text;
                }
            },
        },
    };
    text.push_str(response);
    text
}
