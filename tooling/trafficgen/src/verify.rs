//! Scenario replay and record assertions.
//!
//! For each fixture scenario this module drives a real request through a real
//! `ProxyRuntime`, waits for the emitted `TrafficRecord`, and checks the record
//! against what the scenario promised. That turns "did capture work?" from a
//! manual, client-dependent observation into a deterministic assertion.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use proxy::fixtures::{FixtureIngress, TrafficScenario, traffic_scenarios};
use proxy::{
    BodyContent, ProxyConfig, ProxyOptions, ProxyRuntime, TrafficRecord, ensure_crypto_provider,
};
use tokio::sync::mpsc;

use crate::client::{self, spawn_echo_origin};
use crate::origin::spawn_origin;

/// Time budget for a single scenario's record to arrive.
const RECORD_TIMEOUT: Duration = Duration::from_secs(10);

/// Result of verifying one scenario.
pub struct ScenarioReport {
    pub key: &'static str,
    pub intent: &'static str,
    /// Assertion failures. Empty means the scenario passed.
    pub failures: Vec<String>,
    /// Whether the scenario was skipped (currently unsupported ingress).
    pub skipped: bool,
}

impl ScenarioReport {
    fn passed(&self) -> bool {
        self.failures.is_empty() && !self.skipped
    }
}

/// Aggregate outcome of a full run.
pub struct RunReport {
    pub scenarios: Vec<ScenarioReport>,
}

impl RunReport {
    pub fn passed(&self) -> usize {
        self.scenarios
            .iter()
            .filter(|report| report.passed())
            .count()
    }

    pub fn failed(&self) -> usize {
        self.scenarios
            .iter()
            .filter(|report| !report.failures.is_empty())
            .count()
    }

    pub fn skipped(&self) -> usize {
        self.scenarios
            .iter()
            .filter(|report| report.skipped)
            .count()
    }

    pub fn is_success(&self) -> bool {
        self.failed() == 0
    }
}

/// Replay every scenario (optionally filtered by key substring) and assert the
/// resulting traffic records.
pub async fn run(filter: Option<&str>) -> Result<RunReport> {
    ensure_crypto_provider();

    let origin = spawn_origin().await.context("start fixture origin")?;
    let echo_addr = spawn_echo_origin().await.context("start echo origin")?;

    let proxy_port = ephemeral_port().await?;
    let proxy_addr: SocketAddr = ([127, 0, 0, 1], proxy_port).into();
    let config = ProxyConfig::builder()
        .listen_sockets(vec![proxy_addr])
        .http_port(proxy_port)
        .disable_https_port()
        .capture_body(true)
        .max_clients(64)
        .build();
    let options = ProxyOptions::new(config).with_storage(false);
    let runtime = ProxyRuntime::new(options, None)
        .await
        .map_err(|error| anyhow!("create proxy runtime: {error}"))?;
    let (mut records, _notice_receiver) = runtime
        .run()
        .await
        .map_err(|error| anyhow!("start proxy runtime: {error}"))?;

    wait_for_listener(proxy_addr)
        .await
        .context("proxy never started listening")?;

    let mut scenarios = Vec::new();
    for scenario in traffic_scenarios() {
        if let Some(filter) = filter {
            if !scenario.key.contains(filter) {
                continue;
            }
        }
        scenarios.push(scenario);
    }

    let mut reports = Vec::new();
    for scenario in &scenarios {
        let report =
            verify_scenario(scenario, proxy_addr, origin.addr(), echo_addr, &mut records).await;
        reports.push(report);
    }

    runtime.shutdown();
    Ok(RunReport { scenarios: reports })
}

async fn verify_scenario(
    scenario: &TrafficScenario,
    proxy_addr: SocketAddr,
    origin_addr: SocketAddr,
    echo_addr: SocketAddr,
    records: &mut mpsc::UnboundedReceiver<TrafficRecord>,
) -> ScenarioReport {
    let mut failures = Vec::new();

    match scenario.ingress {
        FixtureIngress::HttpProxy => {
            // Rewrite the public-looking host to the local origin so the run stays
            // offline while the proxy still handles an absolute-form proxy request.
            let absolute_uri = format!("http://{origin_addr}{}", scenario.path);
            match client::send_via_proxy(proxy_addr, scenario.method, &absolute_uri, scenario.host)
                .await
            {
                Ok(outcome) => {
                    if outcome.status != scenario.status {
                        failures.push(format!(
                            "client saw status {} but scenario declares {}",
                            outcome.status, scenario.status
                        ));
                    }
                    let expected = scenario.body.bytes();
                    if outcome.body != expected {
                        failures.push(format!(
                            "client body mismatch: got {} bytes, expected {} bytes",
                            outcome.body.len(),
                            expected.len()
                        ));
                    }
                }
                Err(error) => failures.push(format!("client request failed: {error:#}")),
            }
        }
        FixtureIngress::ConnectPassthrough => {
            let payload = scenario.body.bytes();
            match client::send_via_connect(proxy_addr, echo_addr, &payload).await {
                Ok(outcome) => {
                    if outcome.body != payload {
                        failures.push(
                            "CONNECT relay corrupted the payload; passthrough must be byte-exact"
                                .to_string(),
                        );
                    }
                }
                Err(error) => failures.push(format!("CONNECT request failed: {error:#}")),
            }
        }
        FixtureIngress::Tunnel { .. } => {
            // Tunnel ingress needs the desktop gateway to feed the proxy handler,
            // which is still incomplete (see Issue 3.3 in the tunnel gateway plan).
            // Report as skipped rather than silently passing.
            return ScenarioReport {
                key: scenario.key,
                intent: scenario.intent,
                failures: Vec::new(),
                skipped: true,
            };
        }
    }

    match tokio::time::timeout(RECORD_TIMEOUT, records.recv()).await {
        Ok(Some(record)) => assert_record(scenario, &record, &mut failures),
        Ok(None) => failures.push("traffic channel closed before a record arrived".to_string()),
        Err(_) => failures.push(format!(
            "no traffic record within {}s — capture pipeline is silent",
            RECORD_TIMEOUT.as_secs()
        )),
    }

    ScenarioReport {
        key: scenario.key,
        intent: scenario.intent,
        failures,
        skipped: false,
    }
}

/// Check a captured record against the scenario contract.
fn assert_record(scenario: &TrafficScenario, record: &TrafficRecord, failures: &mut Vec<String>) {
    if record.id.is_empty() {
        failures.push("record has an empty id; the session list needs a stable key".to_string());
    }

    if scenario.method != "CONNECT" && record.request.method != scenario.method {
        failures.push(format!(
            "record method {} does not match scenario method {}",
            record.request.method, scenario.method
        ));
    }

    let Some(response) = record.response.as_ref() else {
        if scenario.method != "CONNECT" {
            failures
                .push("record has no response; the inspector would show a dead row".to_string());
        }
        return;
    };

    if scenario.method != "CONNECT" && response.status_code != scenario.status {
        failures.push(format!(
            "record status {} does not match scenario status {}",
            response.status_code, scenario.status
        ));
    }

    if scenario.method == "CONNECT" {
        return;
    }

    match (scenario.expects_body_capture(), response.body.as_ref()) {
        (true, None) => {
            failures.push("scenario expects a captured body but the record has none".to_string())
        }
        (true, Some(body)) => {
            let expected = scenario.body.bytes();
            if body.size != expected.len() {
                failures.push(format!(
                    "captured body size {} does not match origin payload {}",
                    body.size,
                    expected.len()
                ));
            }
            if matches!(body.content, BodyContent::Empty) {
                failures
                    .push("captured body content is Empty despite a non-empty payload".to_string());
            }
        }
        (false, _) => {}
    }

    if let Some(expected_type) = scenario.body.content_type() {
        let recorded = response
            .content_type
            .as_deref()
            .or_else(|| header_value(&response.headers, "content-type"));
        match recorded {
            Some(value) if value.starts_with(expected_type) => {}
            Some(value) => failures.push(format!(
                "record content-type {value} does not match scenario {expected_type}"
            )),
            None => failures.push(format!("record lost the content-type {expected_type}")),
        }
    }

    for (name, value) in scenario.response_headers {
        match header_value(&response.headers, name) {
            Some(recorded) if recorded == *value => {}
            Some(recorded) => failures.push(format!(
                "record header {name} is {recorded}, expected {value}"
            )),
            None => failures.push(format!("record dropped response header {name}")),
        }
    }
}

fn header_value<'a>(headers: &'a HashMap<String, Vec<String>>, name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .and_then(|(_, values)| values.first())
        .map(String::as_str)
}

async fn ephemeral_port() -> Result<u16> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .context("bind ephemeral port")?;
    let port = listener
        .local_addr()
        .context("ephemeral local addr")?
        .port();
    Ok(port)
}

async fn wait_for_listener(addr: SocketAddr) -> Result<()> {
    for _ in 0..100 {
        if tokio::net::TcpStream::connect(addr).await.is_ok() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err(anyhow!("{addr} never accepted a connection"))
}
