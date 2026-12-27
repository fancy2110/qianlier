use super::*;

fn complete_text(
    body: &proxy::BodyRecord,
    headers: &body::representation::Headers,
    mime: Option<&str>,
) -> Result<String, String> {
    if body.truncated || body.size > body::LIMIT || body::stored_len(body) > body::LIMIT {
        return Err("Incomplete or oversized body".into());
    }
    if body::stored_len(body) != body.size {
        return Err("Body size mismatch".into());
    }
    content::copied(headers, mime, body, Locale::En)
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
        let text = complete_text(
            req.body.as_ref().ok_or("No body")?,
            &req.headers,
            req.content_type.as_deref(),
        )?;
        if req.content_type.as_deref().is_some_and(|m| {
            m.split(';')
                .next()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("application/graphql"))
        }) {
            return Ok(serde_json::json!({"query":text}));
        }
        body::parse_json(text.as_bytes())
    }
}

fn operation(value: &Value) -> Option<String> {
    let query = value
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let name = value
        .get("operationName")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let title = match body::graphql_operation(query, name) {
        Some((kind, "")) => kind.to_ascii_uppercase(),
        Some((kind, selected)) => format!("{} {selected}", kind.to_ascii_uppercase()),
        // A persisted query can supply only a name. Do not guess its type.
        None => name?.to_owned(),
    };
    let variables = value
        .get("variables")
        .map(|v| body::pretty_json(v).unwrap_or_else(|_| v.to_string()))
        .unwrap_or_else(|| "—".into());
    Some(format!("{title}\n{query}\n\nvariables\n{variables}"))
}

pub(in crate::inspector) fn render(record: &proxy::TrafficRecord, locale: Locale) -> String {
    let req = &record.request;
    let get = req.method.eq_ignore_ascii_case("GET");
    let request = if !get && req.body_omitted() {
        locale
            .text("Request body not retained", "请求正文未保留")
            .into()
    } else if !get && req.body.as_ref().is_some_and(|b| b.truncated) {
        locale
            .text("Truncated request. Open Raw.", "请求已截断，请查看 Raw。")
            .into()
    } else {
        request(req)
            .ok()
            .and_then(|v| operation(&v))
            .unwrap_or_else(|| {
                locale
                    .text(
                        "No readable GraphQL operation",
                        "未找到可读取的 GraphQL 操作",
                    )
                    .into()
            })
    };
    let mut text = format!("{request}\n\n{}\n", locale.text("Response", "响应"));
    if record
        .response
        .as_ref()
        .is_some_and(|v| v.status_code == 304)
        && let Some((title, description)) = protocol(record, locale)
    {
        return format!("{text}{title}\n{description}");
    }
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
            Some(b) => match complete_text(b, &r.headers, r.content_type.as_deref())
                .and_then(|text| body::parse_json(text.as_bytes()))
            {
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
