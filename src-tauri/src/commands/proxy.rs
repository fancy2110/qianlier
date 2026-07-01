use tauri::State;
use tracing::debug;

use crate::state::AppState;

#[tauri::command]
pub async fn start_proxy(state: State<'_, AppState>) -> Result<(), String> {
    let mut service = state.service.lock().await;
    let settings = state.settings.lock().await;
    service.connect(&settings).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_proxy(state: State<'_, AppState>) -> Result<(), String> {
    state.service.lock().await.disconnect();
    state
        .system_proxy
        .lock()
        .map_err(|error| error.to_string())?
        .restore()
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn get_proxy_status(state: State<'_, AppState>) -> Result<String, String> {
    let service = state.service.lock().await;
    Ok(format!("{:?}", service.status()))
}

#[tauri::command]
pub async fn breakpoint_respond(
    state: State<'_, AppState>,
    id: String,
    decision: ::proxy::breakpoint::BreakpointDecision,
) -> Result<(), String> {
    let service = state.service.lock().await;
    service
        .respond_breakpoint(&id, decision)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn copy_cert_to_downloads(_state: State<'_, AppState>) -> Result<String, String> {
    let home = dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
    let cert_path = home.join(".qianlier").join("ca").join("root-ca.pem");
    let downloads = home.join("Downloads").join("qianlier-ca.pem");
    match std::fs::copy(&cert_path, &downloads) {
        Ok(_) => Ok(format!("CA certificate copied to {}", downloads.display())),
        Err(e) => Err(format!(
            "Failed to copy cert: {}. Source: {}",
            e,
            cert_path.display()
        )),
    }
}

#[tauri::command]
pub async fn replay_request(
    state: State<'_, AppState>,
    id: String,
) -> Result<crate::model::traffic::TrafficRecord, String> {
    let store = state.traffic_store.lock().await;
    let record = store
        .get_by_id(&id)
        .ok_or_else(|| format!("Record not found: {}", id))?
        .clone();

    let proxy_record = record
        .as_proxy()
        .ok_or_else(|| "Record is not a proxy record".to_string())?
        .clone();

    let req = proxy_record.request.clone();

    let scheme = if req.scheme.as_deref() == Some("https") || proxy_record.metadata.tls_enabled {
        "https"
    } else {
        "http"
    };
    let host = req.host.clone().unwrap_or_else(|| "localhost".to_string());
    let url = format!("{}://{}{}", scheme, host, req.path);

    drop(store);

    let client = reqwest::Client::new();
    let mut request_builder = match req.method.to_uppercase().as_str() {
        "GET" => client.get(&url),
        "POST" => client.post(&url),
        "PUT" => client.put(&url),
        "DELETE" => client.delete(&url),
        "PATCH" => client.patch(&url),
        "HEAD" => client.head(&url),
        "OPTIONS" => client.request(reqwest::Method::OPTIONS, &url),
        _ => client.get(&url),
    };

    for (name, values) in &req.headers {
        for value in values {
            request_builder = request_builder.header(name.as_str(), value.as_str());
        }
    }

    if let Some(body) = &req.body {
        if let proxy::BodyContent::Text(text) = &body.content {
            request_builder = request_builder.body(text.clone());
        }
    }

    let start = std::time::Instant::now();
    let response = request_builder.send().await.map_err(|e| e.to_string())?;
    let duration_ms = start.elapsed().as_millis() as u64;

    let status = response.status().as_u16();
    let response_headers: std::collections::HashMap<String, Vec<String>> = response
        .headers()
        .iter()
        .map(|(k, v)| {
            let key = k.as_str().to_string();
            let value = v.to_str().unwrap_or("").to_string();
            (key, vec![value])
        })
        .collect();

    let response_body_text = response.text().await.map_err(|e| e.to_string())?;
    let content_length = response_body_text.len() as u64;
    let now_ms = chrono::Utc::now().timestamp_millis() as u64;

    let new_record = proxy::TrafficRecord {
        id: uuid::Uuid::new_v4().to_string(),
        request: req,
        response: Some(proxy::ResponseRecord {
            status_code: status,
            status_text: String::new(),
            headers: response_headers,
            body: Some(proxy::BodyRecord::new_text(response_body_text, false)),
            content_type: None,
            content_length: Some(content_length),
        }),
        timing: proxy::TimingRecord {
            start_time: now_ms,
            dns_end: None,
            connect_end: None,
            tls_end: None,
            request_time: None,
            ttfb: None,
            response_time: None,
            end_time: None,
            total_duration_ms: Some(duration_ms),
        },
        metadata: proxy::MetadataRecord {
            client_addr: "replay".to_string(),
            server_addr: host.to_string(),
            tls_enabled: scheme == "https",
            tls_version: None,
            cipher_suite: None,
            http_version: "HTTP/1.1".to_string(),
            tags: vec!["replay".to_string()],
            notes: Some(format!("Replayed from record {}", id)),
        },
        ws_frame: None,
    };

    let traffic_record = crate::model::traffic::TrafficRecord::Proxy(Box::new(new_record));

    let mut store = state.traffic_store.lock().await;
    store.add_traffic_record(traffic_record.clone());

    if let Err(err) = state.traffic_tx.send(traffic_record.clone()) {
        debug!(
            "No traffic subscribers available for replay record: {}",
            err
        );
    }

    Ok(traffic_record)
}
