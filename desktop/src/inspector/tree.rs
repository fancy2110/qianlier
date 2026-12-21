//! Group only the bounded display projection. Filtering, favorites and time
//! ordering operate on real sessions before any headings are inserted.
use super::Row;
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Default)]
pub(super) struct Tree {
    pub paths: bool,
    pub folded: HashMap<String, u64>,
    pub(super) epoch: u64,
    pub(super) arrivals: Arc<HashMap<String, u64>>,
}

impl Tree {
    pub fn parents(&self, row: &Row) -> Vec<String> {
        let host = host_key(row);
        let mut keys = vec![host.clone()];
        if self.paths {
            keys.extend(directories(row).map(|dir| format!("{host}{dir}")));
        }
        keys
    }

    pub fn toggle(&mut self, key: String) {
        if self.folded.remove(&key).is_none() {
            self.folded.insert(key, self.epoch);
        }
    }

    // Track IDs before filtering. Changing a filter, receiving a second
    // CONNECT status, or moving into cold history is not a new arrival.
    pub fn observe(&mut self, records: &[Row]) {
        self.epoch += 1;
        self.arrivals = Arc::new(
            records
                .iter()
                .map(|r| {
                    (
                        r.id.clone(),
                        self.arrivals.get(&r.id).copied().unwrap_or(self.epoch),
                    )
                })
                .collect(),
        );
        if !self.folded.is_empty() {
            let mut keys = std::collections::HashSet::new();
            for row in records {
                let host = host_key(row);
                if self.folded.contains_key(&host) {
                    keys.insert(host.clone());
                }
                for path in directories(row) {
                    let key = format!("{host}{path}");
                    if self.folded.contains_key(&key) {
                        keys.insert(key);
                    }
                }
            }
            self.folded.retain(|key, _| keys.contains(key));
        }
    }

    pub fn group(&self, rows: Vec<Row>, pinned: bool) -> Vec<Row> {
        let mut ranks = HashMap::new();
        let mut groups: Vec<(String, Vec<Row>)> = Vec::new();
        for mut row in rows {
            let key = host_key(&row);
            row.host = Some(key.clone());
            let ix = *ranks.entry(key.clone()).or_insert_with(|| {
                groups.push((key, Vec::new()));
                groups.len() - 1
            });
            groups[ix].1.push(row);
        }
        if !pinned {
            groups.sort_by(|a, b| a.0.cmp(&b.0));
        }
        let mut out = Vec::new();
        for (host, rows) in groups {
            self.branch(&host, "", rows, 0, &mut out);
        }
        out
    }

    fn branch(&self, host: &str, prefix: &str, rows: Vec<Row>, depth: usize, out: &mut Vec<Row>) {
        let key = format!("{host}{prefix}");
        let folded = self.folded.get(&key);
        let added = folded.map_or(0, |since| {
            rows.iter()
                .filter(|r| self.arrivals.get(&r.id).is_some_and(|n| n > since))
                .count()
        });
        let label = if prefix.is_empty() {
            host
        } else {
            prefix.rfind('/').map_or(prefix, |i| &prefix[i..])
        };
        out.push(Row {
            id: format!("group-{key}"),
            record_type: "Group".into(),
            title: label.to_owned(),
            host: Some(host.to_owned()),
            depth,
            count: rows.len(),
            added,
            ..Default::default()
        });
        if folded.is_some() {
            return;
        }
        if !self.paths || depth >= 5 {
            out.extend(rows.into_iter().map(|mut row| {
                row.depth = depth + 1;
                row
            }));
            return;
        }
        // Each directory occupies its first child's position. Direct leaves
        // and repeated URLs retain the stable order of the input.
        let mut children = Vec::new();
        let mut slots = HashMap::new();
        for mut row in rows {
            row.depth = depth + 1;
            let dir = directories(&row).nth(depth);
            if let Some(dir) = dir {
                let ix = *slots.entry(dir.to_owned()).or_insert_with(|| {
                    children.push((Some(dir.to_owned()), Vec::new()));
                    children.len() - 1
                });
                children[ix].1.push(row);
            } else {
                children.push((None, vec![row]));
            }
        }
        for (dir, rows) in children {
            if let Some(dir) = dir {
                self.branch(host, &dir, rows, depth + 1, out);
            } else {
                out.extend(rows);
            }
        }
    }
}

pub(super) fn host_key(row: &Row) -> String {
    let raw = row.host.as_deref().filter(|h| !h.is_empty()).unwrap_or("—");
    proxy::mitm_policy::normalize_host(raw).unwrap_or_else(|| raw.to_lowercase())
}

pub(super) fn directories(row: &Row) -> impl Iterator<Item = &str> {
    let path = row
        .path
        .as_deref()
        .filter(|p| {
            p.starts_with('/')
                && row.method.as_deref() != Some("CONNECT")
                && !matches!(
                    row.inspection,
                    Some(
                        proxy::InspectionMode::TlsPassthrough
                            | proxy::InspectionMode::RawTcp
                            | proxy::InspectionMode::UdpUnsupported
                    )
                )
        })
        .unwrap_or("");
    let path = path.split(['?', '#']).next().unwrap_or("");
    path.match_indices('/')
        .skip(1)
        .take(5)
        .take_while(move |(i, _)| *i <= 512 && !path[..*i].ends_with('/'))
        .map(move |(i, _)| &path[..i])
}
