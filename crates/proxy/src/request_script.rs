//! Synchronous JavaScript in disposable QuickJS realms. The native transport
//! owns authorization, framing and the only commit point for each request.
use http::{HeaderMap, HeaderName, HeaderValue, Method, Uri, header};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const MAX_BODY: usize = 64 * 1024;
const MAX_HEADERS: usize = 32 * 1024;
const TIME: Duration = Duration::from_millis(100);
static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RequestScript {
    pub id: String,
    pub name: String,
    pub method: String,
    pub url_pattern: String,
    pub source: String,
    pub automatic: bool,
    pub sensitive: bool,
    pub destination: String,
}

impl std::fmt::Debug for RequestScript {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RequestScript")
            .field("automatic", &self.automatic)
            .finish_non_exhaustive()
    }
}

impl Default for RequestScript {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: String::new(),
            method: String::new(),
            url_pattern: String::new(),
            source: String::new(),
            automatic: false,
            sensitive: false,
            destination: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Scope,
    Destination,
    Permission,
    Method,
    Headers,
    Body,
    Limit,
    Syntax,
    Runtime,
    Line(u16),
    Async,
    Timeout,
    Busy,
    Unsupported,
}

type Result<T> = std::result::Result<T, Failure>;

fn absolute(raw: &str) -> Result<Uri> {
    let uri: Uri = raw.parse().map_err(|_| Failure::Destination)?;
    let authority = uri.authority().ok_or(Failure::Destination)?;
    if raw.len() > 8192
        || raw.contains(['#', '\\'])
        || !matches!(uri.scheme_str(), Some("http" | "https"))
        || crate::mitm_policy::normalize_host(authority.as_str()).is_none()
        || uri.port_u16() == Some(0)
    {
        return Err(Failure::Destination);
    }
    Ok(uri)
}

fn same_origin(a: &Uri, b: &Uri) -> bool {
    a.scheme() == b.scheme() && a.authority() == b.authority()
}

fn method(value: &str) -> Result<Method> {
    if value.len() > 32
        || value.eq_ignore_ascii_case("CONNECT")
        || value.eq_ignore_ascii_case("TRACE")
    {
        return Err(Failure::Method);
    }
    value.parse().map_err(|_| Failure::Method)
}

impl RequestScript {
    fn scope(&self) -> Result<Uri> {
        let prefix = self
            .url_pattern
            .strip_suffix('*')
            .unwrap_or(&self.url_pattern);
        if prefix.contains(['*', '?'])
            || !prefix
                .split_once("://")
                .is_some_and(|(_, rest)| rest.contains('/'))
        {
            return Err(Failure::Scope);
        }
        absolute(prefix).map_err(|_| Failure::Scope)
    }
    pub fn validate(&self) -> Result<()> {
        let origin = self.scope()?;
        if self.name.trim().is_empty()
            || self.name.len() > 160
            || self.source.trim().is_empty()
            || self.source.len() > 16384
        {
            return Err(Failure::Limit);
        }
        if !self.method.is_empty() {
            method(&self.method)?;
        }
        if !self.destination.is_empty() {
            let dest = absolute(&self.destination)?;
            if dest.path() != "/"
                || dest.query().is_some()
                || same_origin(&dest, &origin)
                || (origin.scheme_str() == Some("https") && dest.scheme_str() != Some("https"))
                || self.sensitive
            {
                return Err(Failure::Destination);
            }
        }
        Ok(())
    }

    pub fn matches(&self, method: &str, url: &str) -> bool {
        let (Ok(scope), Ok(uri)) = (self.scope(), url.parse::<Uri>()) else {
            return false;
        };
        same_origin(&scope, &uri)
            && (self.method.is_empty() || self.method.eq_ignore_ascii_case(method))
            && if self.url_pattern.ends_with('*') {
                crate::rewrite::pattern_matches(&format!("{}*", scope.path()), uri.path())
            } else {
                scope.path() == uri.path()
            }
    }

    /// Only built-in data goes through the preview. Never store a live request.
    pub async fn preview(self) -> Result<String> {
        self.validate()?;
        let fixture = crate::fixtures::scenario("http-json-200").ok_or(Failure::Unsupported)?;
        let mut uri = self.scope()?.to_string();
        if uri.ends_with('/') && self.url_pattern.ends_with('*') {
            uri.push_str("users");
        }
        uri.push_str("?page=1");
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let sample = Message {
            method: if self.method.is_empty() {
                Method::GET
            } else {
                method(&self.method)?
            },
            uri: absolute(&uri)?,
            headers,
            body: Some(fixture.body.bytes()),
        };
        let before = sample.summary(self.sensitive);
        let display_body = self.sensitive || !self.destination.is_empty();
        let after = sample.apply(self).await?.summary(display_body);
        Ok(format!("− {before}\n+ {after}"))
    }
}

fn protected(name: &str) -> bool {
    let key = name.to_ascii_lowercase().replace('_', "-");
    [
        "referer",
        "auth",
        "cookie",
        "token",
        "secret",
        "password",
        "signature",
        "session",
        "api-key",
        "apikey",
        "credential",
        "csrf",
        "xsrf",
    ]
    .iter()
    .any(|part| key.contains(part))
}

fn derived(name: &str) -> bool {
    crate::handler::is_hop_by_hop_header(name)
        || matches!(
            name,
            "host" | "content-length" | "content-encoding" | "proxy-connection" | "expect"
        )
}

fn private_query(uri: &Uri) -> bool {
    form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
        .any(|(key, _)| protected(&key))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<Body>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Body {
    Text(String),
    Bytes(Vec<u8>),
}

pub(crate) struct Message {
    pub method: Method,
    pub uri: Uri,
    pub headers: HeaderMap,
    pub body: Option<Vec<u8>>,
}

impl Message {
    fn summary(&self, display_body: bool) -> String {
        let uri = if private_query(&self.uri) {
            format!("{}?…", self.uri.path())
        } else {
            self.uri.to_string()
        };
        let mut result = format!("{} {}", self.method, uri);
        for (key, value) in &self.headers {
            if !derived(key.as_str()) {
                result.push_str(&format!(
                    "\n  {}  {}",
                    key,
                    if protected(key.as_str()) {
                        "•••"
                    } else {
                        value.to_str().unwrap_or("…")
                    }
                ));
            }
        }
        if display_body && let Some(body) = &self.body {
            result.push_str(&format!(
                "\n  {} B  {}",
                body.len(),
                String::from_utf8_lossy(body)
                    .chars()
                    .take(256)
                    .collect::<String>()
            ));
        }
        result.chars().take(1024).collect()
    }

    pub async fn apply(self, script: RequestScript) -> Result<Self> {
        let slot = SLOTS.try_acquire().map_err(|_| Failure::Busy)?;
        let task = tokio::task::spawn_blocking(move || {
            let _slot = slot;
            self.execute(script)
        });
        tokio::time::timeout(TIME * 2, task)
            .await
            .map_err(|_| Failure::Timeout)?
            .map_err(|_| Failure::Runtime)?
    }

    fn execute(mut self, script: RequestScript) -> Result<Self> {
        script.validate()?;
        if !script.matches(self.method.as_str(), &self.uri.to_string()) {
            return Err(Failure::Scope);
        }
        if !script.destination.is_empty() {
            // A fixed alternative origin gets no data from the source.
            self.uri = absolute(&script.destination)?;
            self.headers.clear();
            self.method = Method::GET;
            self.body = Some(Vec::new());
        }
        if !script.sensitive && private_query(&self.uri) {
            return Err(Failure::Permission);
        }
        if self.headers.len() > 256
            || self
                .headers
                .iter()
                .map(|(k, v)| k.as_str().len() + v.len())
                .sum::<usize>()
                > MAX_HEADERS
        {
            return Err(Failure::Limit);
        }
        let visible = |name: &str| !derived(name) && (script.sensitive || !protected(name));
        let mut headers = Vec::new();
        for (k, v) in &self.headers {
            if visible(k.as_str()) {
                headers.push((
                    k.as_str(),
                    std::str::from_utf8(v.as_bytes()).map_err(|_| Failure::Headers)?,
                ));
            }
        }
        let bytes = self.body.as_ref().filter(|b| {
            (script.sensitive || !script.destination.is_empty())
                && b.len() <= MAX_BODY
                && !self.headers.contains_key(header::CONTENT_ENCODING)
        });
        let input = serde_json::json!({"method":self.method.as_str(),"url":self.uri.to_string(),"headers":headers,"bytes":bytes});
        let out = run(&script.source, input.to_string())?;
        let uri = absolute(&out.url)?;
        if !same_origin(&uri, &self.uri) {
            return Err(Failure::Destination);
        }
        if !script.sensitive && private_query(&uri) {
            return Err(Failure::Permission);
        }
        self.method = method(&out.method)?;
        self.uri = uri;
        if out.headers.len() > 256 {
            return Err(Failure::Limit);
        }
        let mut next = HeaderMap::new();
        for (k, v) in &self.headers {
            if !visible(k.as_str()) && k != header::HOST {
                next.append(k.clone(), v.clone());
            }
        }
        for (k, v) in out.headers {
            let name = HeaderName::from_bytes(k.as_bytes()).map_err(|_| Failure::Headers)?;
            if derived(name.as_str()) {
                return Err(Failure::Headers);
            }
            if !visible(name.as_str()) {
                return Err(Failure::Permission);
            }
            next.append(
                name,
                HeaderValue::from_str(&v).map_err(|_| Failure::Headers)?,
            );
        }
        if next.len() > 256
            || next
                .iter()
                .map(|(k, v)| k.as_str().len() + v.len())
                .sum::<usize>()
                > MAX_HEADERS
        {
            return Err(Failure::Limit);
        }
        if let Some(body) = out.body {
            if bytes.is_none() {
                return Err(Failure::Body);
            }
            let data = match body {
                Body::Text(s) => s.into_bytes(),
                Body::Bytes(b) => b,
            };
            if data.len() > MAX_BODY {
                return Err(Failure::Limit);
            }
            self.body = Some(data);
            for name in ["content-md5", "digest", "content-digest", "repr-digest"] {
                next.remove(name);
            }
        }
        if let Some(data) = &self.body {
            next.remove(header::TRANSFER_ENCODING);
            next.remove(header::CONTENT_LENGTH);
            if !data.is_empty() || matches!(self.method, Method::POST | Method::PUT | Method::PATCH)
            {
                next.insert(header::CONTENT_LENGTH, HeaderValue::from(data.len()));
            }
        }
        self.headers = next;
        Ok(self)
    }
}

fn run(source: &str, input: String) -> Result<Output> {
    let started = Instant::now();
    let runtime = rquickjs::Runtime::new().map_err(|_| Failure::Busy)?;
    runtime.set_memory_limit(12 * 1024 * 1024);
    runtime.set_max_stack_size(256 * 1024);
    runtime.set_interrupt_handler(Some(Box::new(move || started.elapsed() >= TIME)));
    let asynchronous = std::rc::Rc::new(std::cell::Cell::new(false));
    let flag = asynchronous.clone();
    runtime.set_promise_hook(Some(Box::new(move |_, _, _, _| flag.set(true))));
    let context = rquickjs::Context::full(&runtime).map_err(|_| Failure::Busy)?;
    let raw = context.with(|ctx| {
        let api: rquickjs::Function = ctx
            .eval(include_str!("request_api.js"))
            .map_err(|_| Failure::Runtime)?;
        let compile: rquickjs::Function = ctx
            .globals()
            .get("Function")
            .map_err(|_| Failure::Runtime)?;
        let run: rquickjs::Function = compile
            .call(("request", format!("\"use strict\";\n{source}")))
            .map_err(|_| Failure::Syntax)?;
        api.call::<_, String>((input, run)).map_err(|_| {
            // Never surface exception text, stack frames or source. Function()
            // prepends two lines, and strict mode adds one more.
            let exception = ctx
                .catch()
                .into_object()
                .and_then(rquickjs::Exception::from_object);
            exception
                .and_then(|e| e.stack())
                .and_then(|stack| {
                    stack
                        .lines()
                        .filter(|line| line.contains("anonymous"))
                        .find_map(|line| {
                            let (_, pos) = line.split_once("<input>:")?;
                            let n = pos.split(':').next()?.parse::<u16>().ok()?.checked_sub(3)?;
                            (n > 0 && usize::from(n) <= source.lines().count())
                                .then_some(Failure::Line(n))
                        })
                })
                .unwrap_or(Failure::Runtime)
        })
    });
    if started.elapsed() >= TIME {
        return Err(Failure::Timeout);
    }
    if asynchronous.get() || runtime.is_job_pending() {
        return Err(Failure::Async);
    }
    let raw = raw?;
    if raw.len() > 384 * 1024 {
        return Err(Failure::Limit);
    }
    serde_json::from_str(&raw).map_err(|_| Failure::Runtime)
}
