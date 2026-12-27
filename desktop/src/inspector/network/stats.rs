use super::*;
use std::collections::HashMap;

pub(super) const DIMENSIONS: [(&str, &str); 9] = [
    ("API", "API"),
    ("Host", "域名"),
    ("Path", "路径"),
    ("Method", "方法"),
    ("Status", "状态"),
    ("Protocol", "协议"),
    ("Device", "设备"),
    ("Source", "来源"),
    ("Port", "端口"),
];
pub(super) const PHASES: [(&str, &str); 11] = [
    ("Total", "总耗时"),
    ("Proxy waits", "代理等待"),
    ("DNS", "DNS"),
    ("TCP", "TCP"),
    ("TLS", "TLS"),
    ("Write", "写请求"),
    ("First read", "等首字节"),
    ("To headers", "至响应头"),
    ("Download", "下载"),
    ("Client TLS", "客户端 TLS"),
    ("Tunnel dial", "透传拨号"),
];
pub(super) const SORT: [(&str, &str); 8] = [
    ("P95", "P95"),
    ("Count", "次数"),
    ("Upload", "上传"),
    ("Download", "下载"),
    ("Error %", "失败率"),
    ("Mean", "均值"),
    ("P50", "P50"),
    ("P99", "P99"),
];
pub(super) const PERIODS: [(&str, &str); 5] = [
    ("All", "全部"),
    ("1 min", "1 分钟"),
    ("5 min", "5 分钟"),
    ("1 h", "1 小时"),
    ("24 h", "24 小时"),
];
pub(super) const WINDOWS: [u64; 5] = [0, 60000, 300000, 3600000, 86400000];

#[derive(Default, Clone, PartialEq, Eq)]
pub(in crate::inspector) struct Options {
    pub dimension: usize,
    pub phase: usize,
    pub sort: usize,
    pub ascending: bool,
    pub period: usize,
    pub filters: Vec<(usize, String)>,
}

pub(super) fn host(value: &str) -> &str {
    let value = value
        .rsplit('@')
        .next()
        .unwrap_or("")
        .split(['?', '#', '/'])
        .next()
        .unwrap_or("");
    if let Some(ip) = value.strip_prefix('[').and_then(|s| s.split_once(']')) {
        ip.0
    } else if value.matches(':').count() == 1 {
        value.split(':').next().unwrap_or("")
    } else {
        value
    }
}
// Use the recorded request target, never a rewritten dial target or a
// response peer. Replay may store a bare host and a port only in the URI.
fn endpoint(row: &Row) -> (String, Option<u16>) {
    let absolute = row
        .url
        .as_deref()
        .and_then(|s| s.split_once("://"))
        .filter(|(scheme, _)| {
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
        });
    let (scheme, authority) =
        absolute.unwrap_or((row.protocol_label(), row.host.as_deref().unwrap_or("")));
    let authority = authority
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('@')
        .next()
        .unwrap_or("");
    let domain = host(authority).to_ascii_lowercase();
    let port = authority
        .strip_prefix('[')
        .and_then(|v| v.split_once("]:").map(|(_, p)| p))
        .or_else(|| {
            authority
                .split_once(':')
                .filter(|(_, p)| !p.contains(':'))
                .map(|(_, p)| p)
        });
    let port = match port {
        Some(v) => v.parse().ok(),
        None if scheme.eq_ignore_ascii_case("https") => Some(443),
        None if scheme.eq_ignore_ascii_case("http") => Some(80),
        _ => None,
    };
    (
        if domain.is_empty() {
            "—".into()
        } else {
            domain
        },
        port,
    )
}

fn key(row: &Row, dim: usize) -> String {
    let path = row
        .path
        .as_deref()
        .unwrap_or("")
        .split(['?', '#'])
        .next()
        .filter(|v| v.starts_with('/'))
        .unwrap_or("—");
    // Drop matrix parameters per segment without collapsing distinct children.
    let clean;
    let path = if path.contains(';') {
        clean = path
            .split('/')
            .map(|part| part.split_once(';').map_or(part, |(name, _)| name))
            .collect::<Vec<_>>()
            .join("/");
        clean.as_str()
    } else {
        path
    };
    let method = row.method.as_deref().unwrap_or("—");
    match dim {
        0 => {
            let (mut domain, port) = endpoint(row);
            if domain.contains(':') {
                domain = format!("[{domain}]");
            }
            if let Some(port) = port {
                domain = format!("{domain}:{port}");
            }
            format!("{method} {domain} {path}")
        }
        1 => endpoint(row).0,
        8 => endpoint(row)
            .1
            .map_or_else(|| "—".into(), |p| p.to_string()),
        2 => path.to_owned(),
        3 => method.to_owned(),
        4 => row
            .status_code
            .map_or_else(|| "—".into(), |v| v.to_string()),
        5 => format!("{} {}", row.protocol_label(), row.http_version),
        7 if row.replay_of.is_some() => "Replay".into(),
        7 if row.tunnel => "Tunnel".into(),
        7 if row.tags.iter().any(|t| t == "har-import") => "HAR".into(),
        7 => "Proxy".into(),
        _ => row
            .device_id
            .clone()
            .or_else(|| row.device_name.clone())
            .unwrap_or_else(|| "—".into()),
    }
}
#[derive(Default)]
pub(super) struct Bucket {
    pub count: usize,
    pub failed: usize,
    pub outcomes: usize,
    pub upload: u64,
    pub download: u64,
    pub up_n: usize,
    pub down_n: usize,
    pub legacy: usize,
    pub revalidated: usize,
    pub compress: usize,
    pub encoded: usize,
    pub large: usize,
    pub missing: usize,
    pub truncated: usize,
    pub values: Vec<u64>,
    pub mean: Option<u64>,
    pub slow: Option<(String, u64)>,
}

pub(super) fn percentile(v: &[u64], p: usize) -> Option<u64> {
    v.get((v.len() * p).div_ceil(100).checked_sub(1)?).copied()
}
impl Bucket {
    fn add(&mut self, r: &Row, phase: usize) {
        let m = &r.measurement;
        self.count += 1;
        let failed = m.failure || r.tunnel_error || r.status_code.is_some_and(|s| s >= 400);
        self.failed += usize::from(failed);
        self.outcomes +=
            usize::from(failed || (!m.pending && r.status_code.is_some_and(|s| s > 0)));
        self.legacy += usize::from(m.legacy);
        if let Some(n) = m.upload {
            self.upload = self.upload.saturating_add(n);
            self.up_n += 1;
        }
        if let Some(n) = m.download {
            self.download = self.download.saturating_add(n);
            self.down_n += 1;
            self.large += usize::from(n >= 1024 * 1024);
            self.compress += usize::from(n >= 16 * 1024 && m.compressible && !m.encoded);
        }
        self.encoded += usize::from(m.encoded);
        self.revalidated += usize::from(m.revalidated);
        self.missing += usize::from(m.missing);
        self.truncated += usize::from(m.truncated);
        if let Some(us) = m.phases[phase] {
            self.values.push(us);
            if self.slow.as_ref().is_none_or(|(_, max)| *max < us) {
                self.slow = Some((r.id.clone(), us));
            }
        }
    }
    fn finish(&mut self) {
        self.values.sort_unstable();
        self.mean = self
            .values
            .iter()
            .map(|v| *v as u128)
            .sum::<u128>()
            .checked_div(self.values.len() as u128)
            .map(|v| v as u64);
    }
    pub fn p(&self, p: usize) -> Option<u64> {
        percentile(&self.values, p)
    }
    fn order(&self, i: usize) -> Option<u64> {
        match i {
            0 => self.p(95),
            1 => Some(self.count as u64),
            2 => (self.up_n > 0).then_some(self.upload),
            3 => (self.down_n > 0).then_some(self.download),
            4 => (self.failed * 100000)
                .checked_div(self.outcomes)
                .map(|v| v as u64),
            5 => self.mean,
            6 => self.p(50),
            _ => self.p(99),
        }
    }
}
#[derive(Default)]
pub(super) struct Group {
    pub key: String,
    pub current: Bucket,
    pub previous: Option<Box<Bucket>>,
    pub dominant: Option<(usize, u64, usize)>,
}
#[derive(Default)]
pub(in crate::inspector) struct Report {
    pub(super) rows: Vec<Group>,
    pub(super) count: usize,
    pub(super) previous: usize,
    pub(super) start: u64,
    pub(super) end: u64,
    pub(super) excluded: usize,
    pub(super) options: Options,
}

impl Options {
    pub(in crate::inspector) fn compute(&self, records: &[Row]) -> Report {
        let mut report = Report {
            options: self.clone(),
            ..Default::default()
        };
        let period = WINDOWS[self.period];
        let end = records.iter().map(|r| r.start_time).max().unwrap_or(0);
        let start = if period == 0 {
            records.iter().map(|r| r.start_time).min().unwrap_or(0)
        } else {
            end.saturating_sub(period - 1)
        };
        report.start = start;
        report.end = end;
        // Link matching row indices by key. This keeps one index per
        // session and avoids allocating a phase accumulator per distinct URL.
        let mut heads = HashMap::new();
        let mut links = vec![None; records.len()];
        for (index, r) in records.iter().enumerate() {
            if r.start_time < start.saturating_sub(period) {
                continue;
            }
            if r.measurement.pending
                || (self.phase < 9 && r.method.as_deref() == Some("CONNECT"))
                || (self.phase >= 9
                    && (r.method.as_deref() != Some("CONNECT")
                        || r.measurement.phases[self.phase].is_none()))
                || r.method.as_deref() == Some("WS")
                || r.status_code == Some(101)
            {
                report.excluded += 1;
                continue;
            }
            if self.filters.iter().any(|(i, k)| key(r, *i) != *k) {
                continue;
            }
            links[index] = heads.insert(key(r, self.dimension), index);
        }
        report.rows.reserve_exact(heads.len());
        for (key, head) in heads {
            let mut group = Group {
                key,
                ..Default::default()
            };
            let mut totals = [(0u128, 0usize); PHASES.len()];
            let mut cursor = Some(head);
            while let Some(index) = cursor {
                cursor = links[index];
                let r = &records[index];
                if r.start_time < start {
                    report.previous += 1;
                    group.previous.get_or_insert_default().add(r, self.phase);
                    continue;
                }
                report.count += 1;
                group.current.add(r, self.phase);
                for (i, sample) in r.measurement.phases.iter().enumerate() {
                    if let Some(us) = sample
                        && !matches!(i, 0 | 7)
                    {
                        totals[i].0 += *us as u128;
                        totals[i].1 += 1;
                    }
                }
            }
            group.current.finish();
            if let Some(previous) = &mut group.previous {
                previous.finish();
            }
            group.dominant = totals
                .into_iter()
                .enumerate()
                .filter_map(|(i, (sum, count))| {
                    Some((i, sum.checked_div(count as u128)? as u64, count))
                })
                .max_by_key(|x| x.1);
            report.rows.push(group);
        }
        drop(links);
        report.rows.sort_unstable_by(|a, b| {
            match (a.current.order(self.sort), b.current.order(self.sort)) {
                (Some(x), Some(y)) if !self.ascending => y.cmp(&x),
                (Some(x), Some(y)) => x.cmp(&y),
                (x, y) => y.cmp(&x),
            }
            .then_with(|| a.key.cmp(&b.key))
        });
        report
    }
}

#[cfg(test)]
mod tests {
    use super::{Options, Row, percentile};
    #[test]
    fn api_separates_effective_ports_and_host_groups_them() {
        let rows = [
            (
                "EXAMPLE.test:8080",
                "http://example.test:8080/items?token=a",
            ),
            ("example.test", "http://example.test:8081/items?token=b"),
            ("example.test", "https://example.test/items"),
            (
                "user:pass@example.test:443",
                "https://user:pass@example.test:443/items",
            ),
        ]
        .into_iter()
        .map(|(host, url)| Row {
            method: Some("GET".into()),
            host: Some(host.into()),
            url: Some(url.into()),
            path: Some("/items?token=private".into()),
            ..Default::default()
        })
        .collect::<Vec<_>>();
        let api = Options::default().compute(&rows);
        assert_eq!(api.rows.len(), 3);
        assert!(
            api.rows
                .iter()
                .any(|g| g.key == "GET example.test:443 /items" && g.current.count == 2)
        );
        assert!(
            api.rows
                .iter()
                .any(|g| g.key == "GET example.test:8081 /items")
        );
        let hosts = Options {
            dimension: 1,
            ..Default::default()
        }
        .compute(&rows);
        assert_eq!(hosts.rows.len(), 1);
        assert_eq!(hosts.rows[0].key, "example.test");
        assert_eq!(hosts.rows[0].current.count, 4);
        let ports = Options {
            dimension: 8,
            ..Default::default()
        }
        .compute(&rows);
        assert_eq!(ports.rows.len(), 3);
        let ipv6 = Row {
            url: Some("/items".into()),
            host: Some("[::1]:9000".into()),
            ..rows[0].clone()
        };
        assert_eq!(super::key(&ipv6, 0), "GET [::1]:9000 /items");
        assert_eq!(super::key(&ipv6, 1), "::1");
        let post = Row {
            method: Some("POST".into()),
            path: Some("/items;session=private/details;id=secret?debug=true".into()),
            ..rows[0].clone()
        };
        assert_eq!(
            super::key(&post, 0),
            "POST example.test:8080 /items/details"
        );
        assert_eq!(super::key(&post, 2), "/items/details");
    }
    #[test]
    fn sorting_filters_and_tunnel_boundaries() {
        let mut rows = [Row::default(), Row::default(), Row::default()];
        for (i, r) in rows.iter_mut().enumerate() {
            r.method = Some(if i == 2 { "CONNECT" } else { "GET" }.into());
            r.host = Some(format!("{i}.test"));
            r.path = Some("/resource;session=private".into());
            r.measurement.download = Some(100 + i as u64);
        }
        rows[2].measurement.phases[10] = Some(200);
        let mut opts = Options {
            sort: 3,
            ..Default::default()
        };
        let report = opts.compute(&rows);
        assert_eq!((report.count, report.excluded), (2, 1));
        assert_eq!(report.rows[0].key, "GET 1.test /resource");
        opts.ascending = true;
        assert_eq!(opts.compute(&rows).rows[0].key, "GET 0.test /resource");
        opts.filters.push((1, "1.test".into()));
        assert_eq!(opts.compute(&rows).count, 1);
        opts.filters.clear();
        opts.phase = 9;
        assert_eq!(opts.compute(&rows).count, 0);
        opts.phase = 10;
        assert_eq!(opts.compute(&rows).count, 1);
    }

    #[test]
    fn distributions_periods_and_private_keys() {
        let mut records = (1..=10000)
            .map(|v| {
                let mut r = Row {
                    id: v.to_string(),
                    start_time: 100000 + v,
                    host: Some("user:pw@api.test:443".into()),
                    method: Some("GET".into()),
                    path: Some("/data?token=hidden".into()),
                    status_code: Some(if v % 10 == 0 { 500 } else { 200 }),
                    ..Default::default()
                };
                r.measurement.phases[0] = Some(v);
                r
            })
            .collect::<Vec<_>>();
        let mut old = records[0].clone();
        old.start_time = 40000;
        records.push(old);
        let mut missing = records[0].clone();
        missing.measurement.phases[0] = None;
        records.push(missing);
        let now = std::time::Instant::now();
        let report = Options {
            period: 1,
            ..Default::default()
        }
        .compute(&records);
        eprintln!("{} summary rows in {:?}", records.len(), now.elapsed());
        let g = &report.rows[0];
        assert_eq!(g.key, "GET api.test:443 /data");
        assert_eq!(
            (
                g.current.count,
                g.previous.as_ref().unwrap().count,
                g.current.failed
            ),
            (10001, 1, 1000)
        );
        assert_eq!(
            (g.current.p(50), g.current.p(95), g.current.p(99)),
            (Some(5000), Some(9500), Some(9900))
        );
        assert_eq!(g.current.slow.as_ref().unwrap().0, "10000");
        assert_eq!(percentile(&[], 95), None);
        assert_eq!(
            Options {
                phase: 2,
                ..Default::default()
            }
            .compute(&records)
            .rows[0]
                .current
                .mean,
            None
        );
    }
}
