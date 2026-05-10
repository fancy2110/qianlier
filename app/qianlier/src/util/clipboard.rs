use crate::model::traffic::TrafficRecord;

pub fn copy_url(record: &TrafficRecord) -> Option<String> {
    record.as_proxy().map(|r| r.request.uri.clone())
}

pub fn copy_as_curl(record: &TrafficRecord) -> Option<String> {
    let r = record.as_proxy()?;
    let mut cmd = format!("curl -X {} '{}'", r.request.method, r.request.uri);
    if let Some(ref host) = r.request.host {
        cmd.push_str(&format!(" -H 'Host: {}'", host));
    }
    if let Some(ref ct) = r.request.content_type {
        cmd.push_str(&format!(" -H 'Content-Type: {}'", ct));
    }
    Some(cmd)
}
