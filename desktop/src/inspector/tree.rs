//! Group only the bounded display projection. Filtering, favorites and time
//! ordering operate on real sessions before any headings are inserted.
//!
//! Host, path and tunnel buckets use separate typed key spaces. The same key
//! constructors feed grouping, ancestor lookup, folding cleanup, keyboard
//! navigation and reveal so a key can never collide across kinds or depend on
//! display order, counts, timestamps or the first member ID.
use super::{HostTitleCandidates, Row};
use qianlier::model::status::{StatusClass, StatusKind};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum GroupKey {
    Host(String),
    Path { host: String, prefix: String },
    Tunnel(TunnelKey),
}

impl GroupKey {
    pub(super) fn id(&self) -> String {
        match self {
            Self::Host(host) => format!("group-{host}"),
            Self::Path { host, prefix } => format!("group-{host}{prefix}"),
            Self::Tunnel(key) => key.id(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum TunnelSource {
    Local,
    Tunnel,
}

impl TunnelSource {
    fn code(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Tunnel => "tunnel",
        }
    }
}

/// Terminal state of a finished native CONNECT, taken from the shared status
/// table (#355). Bucket keys only partition on these shared status kinds.
pub(super) fn tunnel_state_code(state: StatusKind) -> &'static str {
    match state {
        StatusKind::ConnectDecrypted => "decrypted",
        StatusKind::ConnectPassthrough => "passthrough",
        StatusKind::ConnectDialFailed => "dial-failed",
        StatusKind::ConnectClientTlsFailed => "tls-failed",
        _ => "other",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct TunnelKey {
    pub host: String,
    pub port: u16,
    pub state: StatusKind,
    pub source: TunnelSource,
    pub device: Option<String>,
    pub app: Option<String>,
    pub favorite: bool,
}

impl TunnelKey {
    fn id(&self) -> String {
        format!(
            "group-tunnel:{}:{}:{}:{}:{}:{}:{}",
            escape_id(&self.host),
            self.port,
            tunnel_state_code(self.state),
            self.source.code(),
            option_id(self.device.as_deref()),
            option_id(self.app.as_deref()),
            u8::from(self.favorite),
        )
    }

    pub(super) fn authority(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

fn escape_id(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '%' => out.push_str("%25"),
            ':' => out.push_str("%3A"),
            '/' => out.push_str("%2F"),
            '#' => out.push_str("%23"),
            _ => out.push(ch),
        }
    }
    out
}

fn option_id(value: Option<&str>) -> String {
    value.map_or_else(|| "~".to_owned(), |value| format!("={}", escape_id(value)))
}

/// Display summary for a collapsed/expanded tunnel bucket. Reasons inside a
/// bucket are never copied from the first member; only a stage shared by every
/// member is exposed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TunnelBucketInfo {
    pub state: StatusKind,
    /// Shared classification common to every member of the bucket.
    pub status: Option<StatusClass>,
    /// A response code only when every raw member record has the same code.
    /// Kept separate because TLS classification may synthesize 525 for display.
    pub response_code: Option<u16>,
    pub earliest_start: u64,
    pub latest_start: u64,
    pub unknown_source: bool,
}

#[derive(Clone)]
pub(super) struct Tree {
    pub paths: bool,
    pub(super) folded: HashMap<GroupKey, u64>,
    pub(super) expanded: HashSet<GroupKey>,
    pub(super) since: HashMap<GroupKey, u64>,
    pub(super) epoch: u64,
    pub(super) arrivals: Arc<HashMap<String, u64>>,
    pub(super) dataset: u64,
    pub(super) reveal: Option<String>,
}

impl Default for Tree {
    fn default() -> Self {
        Self {
            paths: true,
            folded: HashMap::new(),
            expanded: HashSet::new(),
            since: HashMap::new(),
            epoch: 0,
            arrivals: Arc::new(HashMap::new()),
            dataset: 0,
            reveal: None,
        }
    }
}

impl Tree {
    /// Release projection state for a clear or a dataset switch while keeping
    /// the user's path-grouping preference.
    pub fn reset_data(&mut self) {
        self.folded.clear();
        self.expanded.clear();
        self.since.clear();
        self.epoch = 0;
        self.arrivals = Arc::new(HashMap::new());
        self.reveal = None;
    }

    pub fn set_dataset(&mut self, dataset: u64) {
        if self.dataset != dataset {
            self.dataset = dataset;
            self.reset_data();
        }
    }

    pub fn has_state(&self) -> bool {
        !self.folded.is_empty() || !self.expanded.is_empty() || !self.since.is_empty()
    }

    pub fn request_reveal(&mut self, id: String) {
        self.reveal = Some(id);
    }

    pub fn take_reveal(&mut self) -> Option<String> {
        self.reveal.take()
    }

    pub fn is_folded(&self, key: &GroupKey) -> bool {
        match key {
            GroupKey::Host(_) | GroupKey::Path { .. } => self.folded.contains_key(key),
            // Tunnel buckets are folded until the user explicitly expands them.
            GroupKey::Tunnel(_) => !self.expanded.contains(key),
        }
    }

    pub fn reveal(&mut self, key: &GroupKey) {
        match key {
            GroupKey::Host(_) | GroupKey::Path { .. } => {
                self.folded.remove(key);
            }
            GroupKey::Tunnel(_) => {
                self.expanded.insert(key.clone());
            }
        }
    }

    pub fn toggle(&mut self, key: GroupKey) {
        match key {
            GroupKey::Host(_) | GroupKey::Path { .. } => {
                if self.folded.remove(&key).is_none() {
                    self.folded.insert(key, self.epoch);
                }
            }
            GroupKey::Tunnel(_) => {
                if self.expanded.remove(&key) {
                    // Folding again resets the new-member baseline.
                    self.since.insert(key, self.epoch);
                } else {
                    self.expanded.insert(key);
                }
            }
        }
    }

    /// All ancestors of a real row in top-down order. Shared by observe
    /// cleanup, reveal, keyboard navigation and parents.
    pub fn ancestors(&self, row: &Row, favorites: &HashSet<String>) -> Vec<GroupKey> {
        let host = host_key(row);
        let mut keys = vec![GroupKey::Host(host.clone())];
        if self.paths {
            keys.extend(directories(row).map(|dir| GroupKey::Path {
                host: host.clone(),
                prefix: dir.to_owned(),
            }));
        }
        if let Some(key) = tunnel_key(row, favorites) {
            keys.push(GroupKey::Tunnel(key));
        }
        keys
    }

    pub fn parents(&self, row: &Row) -> Vec<GroupKey> {
        self.ancestors(row, &HashSet::new())
    }

    // Track IDs before filtering. Changing a filter, receiving a second
    // CONNECT status, or moving into cold history is not a new arrival.
    pub fn observe(&mut self, records: &[Row], favorites: &HashSet<String>) {
        self.epoch += 1;
        let epoch = self.epoch;
        let mut next = HashMap::with_capacity(records.len());
        for row in records {
            let arrival = self.arrivals.get(&row.id).copied().unwrap_or(epoch);
            next.entry(row.id.clone()).or_insert(arrival);
        }
        self.arrivals = Arc::new(next);
        if !self.has_state() {
            return;
        }
        // Only build the key kinds that actually have folding state.
        let need_host = self
            .folded
            .keys()
            .any(|key| matches!(key, GroupKey::Host(_)));
        let need_path = self
            .folded
            .keys()
            .any(|key| matches!(key, GroupKey::Path { .. }));
        let need_tunnel = self
            .expanded
            .iter()
            .chain(self.since.keys())
            .any(|key| matches!(key, GroupKey::Tunnel(_)));
        let mut alive = HashSet::new();
        for row in records {
            if need_host || need_path {
                let host = host_key(row);
                if need_host {
                    let key = GroupKey::Host(host.clone());
                    if self.folded.contains_key(&key) {
                        alive.insert(key);
                    }
                }
                if need_path {
                    for dir in directories(row) {
                        let key = GroupKey::Path {
                            host: host.clone(),
                            prefix: dir.to_owned(),
                        };
                        if self.folded.contains_key(&key) {
                            alive.insert(key);
                        }
                    }
                }
            }
            if need_tunnel && let Some(key) = tunnel_key(row, favorites) {
                let key = GroupKey::Tunnel(key);
                if self.expanded.contains(&key) || self.since.contains_key(&key) {
                    alive.insert(key);
                }
            }
        }
        self.folded.retain(|key, _| alive.contains(key));
        self.expanded.retain(|key| alive.contains(key));
        self.since.retain(|key, _| alive.contains(key));
    }

    pub fn group(&mut self, rows: Vec<Row>, pinned: bool, favorites: &HashSet<String>) -> Vec<Row> {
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
        let host_titles =
            Self::host_display_title_candidates(groups.iter().map(|(host, _)| host.as_str()));
        let mut out = Vec::new();
        for (host, rows) in groups {
            self.branch(&host, "", rows, 0, favorites, &mut out);
        }
        for row in out
            .iter_mut()
            .filter(|row| row.depth == 0 && matches!(row.group.as_ref(), Some(GroupKey::Host(_))))
        {
            if let Some(host) = row.host.as_deref() {
                row.display_title = host_titles.get(host).cloned();
            }
        }
        out
    }

    // Build width-shaped literal snippets once for the already projected host
    // siblings. Only this display metadata changes; grouping still uses the
    // canonical host key carried by the row and its GroupKey.
    fn host_display_title_candidates<'a>(
        hosts: impl IntoIterator<Item = &'a str>,
    ) -> HashMap<String, HostTitleCandidates> {
        let mut hosts = hosts.into_iter().map(str::to_owned).collect::<Vec<_>>();
        hosts.sort();
        hosts.dedup();
        let literal_pools = hosts
            .iter()
            .map(|host| Self::host_literal_candidates(host))
            .collect::<Vec<_>>();
        let mut literal_counts = HashMap::<String, usize>::new();
        for pool in &literal_pools {
            for candidate in pool {
                *literal_counts.entry(candidate.clone()).or_default() += 1;
            }
        }
        hosts
            .iter()
            .zip(literal_pools)
            .map(|(host, pool)| {
                let literal = pool
                    .into_iter()
                    .filter(|candidate| literal_counts.get(candidate) == Some(&1))
                    .collect();
                (host.clone(), HostTitleCandidates { literal })
            })
            .collect()
    }

    fn host_literal_candidates(host: &str) -> Vec<String> {
        const EDGE_LIMIT: usize = 24;
        const COMBINED_EDGE_LIMIT: usize = 12;
        const LABEL_FRAGMENT_LIMIT: usize = 12;

        let graphemes = host.graphemes(true).collect::<Vec<_>>();
        let mut candidates = HashSet::from([host.to_owned()]);
        for width in 1..=EDGE_LIMIT.min(graphemes.len().saturating_sub(1)) {
            candidates.insert(format!("{}…", graphemes[..width].concat()));
            candidates.insert(format!(
                "…{}",
                graphemes[graphemes.len() - width..].concat()
            ));
        }
        let max_edge = COMBINED_EDGE_LIMIT.min(graphemes.len().saturating_sub(2));
        for prefix in 1..=max_edge {
            for suffix in 1..=max_edge.min(graphemes.len() - prefix - 1) {
                candidates.insert(format!(
                    "{}…{}",
                    graphemes[..prefix].concat(),
                    graphemes[graphemes.len() - suffix..].concat()
                ));
            }
        }

        // Include short literal windows inside each hostname label so a
        // middle-only sibling difference can remain visible in a narrow title
        // slot. Half-window steps keep this bounded while covering long labels.
        {
            let mut add_window = |start: usize, end: usize| {
                let mut candidate = String::new();
                if start > 0 {
                    candidate.push('…');
                }
                candidate.push_str(&graphemes[start..end].concat());
                if end < graphemes.len() {
                    candidate.push('…');
                }
                candidates.insert(candidate);
            };
            let mut label_start = 0;
            for label in host.split('.') {
                let label_graphemes = label.graphemes(true).count();
                let label_end = label_start + label_graphemes;
                for width in 1..=LABEL_FRAGMENT_LIMIT.min(label_graphemes) {
                    add_window(label_start, label_start + width);
                    add_window(label_end - width, label_end);
                }
                if label_graphemes > 0 {
                    let window_width = LABEL_FRAGMENT_LIMIT.min(label_graphemes);
                    let last_start = label_end - window_width;
                    let step = (window_width / 2).max(1);
                    for start in (label_start..=last_start).step_by(step) {
                        add_window(start, start + window_width);
                    }
                    add_window(last_start, label_end);
                }
                label_start = label_end.saturating_add(1);
            }
        }

        let mut fragments = candidates
            .into_iter()
            .filter(|candidate| candidate != host)
            .collect::<Vec<_>>();
        fragments.sort_by(|left, right| {
            left.graphemes(true)
                .count()
                .cmp(&right.graphemes(true).count())
                .then_with(|| left.cmp(right))
        });
        let mut ordered = Vec::with_capacity(fragments.len() + 1);
        ordered.push(host.to_owned());
        ordered.extend(fragments);
        ordered
    }

    fn branch(
        &mut self,
        host: &str,
        prefix: &str,
        rows: Vec<Row>,
        depth: usize,
        favorites: &HashSet<String>,
        out: &mut Vec<Row>,
    ) {
        let key = if prefix.is_empty() {
            GroupKey::Host(host.to_owned())
        } else {
            GroupKey::Path {
                host: host.to_owned(),
                prefix: prefix.to_owned(),
            }
        };
        let folded = self.is_folded(&key);
        let added = match &key {
            GroupKey::Host(_) | GroupKey::Path { .. } => self
                .folded
                .get(&key)
                .map_or(0, |since| distinct_new_count(&rows, &self.arrivals, *since)),
            GroupKey::Tunnel(_) => self
                .since
                .get(&key)
                .map_or(0, |since| distinct_new_count(&rows, &self.arrivals, *since)),
        };
        let label = if prefix.is_empty() {
            host
        } else {
            prefix.rfind('/').map_or(prefix, |i| &prefix[i..])
        };
        out.push(Row {
            id: key.id(),
            record_type: "Group".into(),
            group: Some(key),
            title: label.to_owned(),
            host: Some(host.to_owned()),
            depth,
            count: distinct_count(&rows),
            added,
            ..Default::default()
        });
        if folded {
            return;
        }
        if depth == 0 {
            self.branch_host(host, rows, depth, favorites, out);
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
        let mut children: Vec<(Option<String>, Vec<Row>)> = Vec::new();
        let mut slots: HashMap<String, usize> = HashMap::new();
        for mut row in rows {
            row.depth = depth + 1;
            let dir = directories(&row).nth(depth).map(str::to_owned);
            if let Some(dir) = dir {
                let ix = *slots.entry(dir.clone()).or_insert_with(|| {
                    children.push((Some(dir), Vec::new()));
                    children.len() - 1
                });
                children[ix].1.push(row);
            } else {
                children.push((None, vec![row]));
            }
        }
        for (dir, rows) in children {
            if let Some(dir) = dir {
                self.branch(host, &dir, rows, depth + 1, favorites, out);
            } else {
                out.extend(rows);
            }
        }
    }

    fn branch_host(
        &mut self,
        host: &str,
        rows: Vec<Row>,
        depth: usize,
        favorites: &HashSet<String>,
        out: &mut Vec<Row>,
    ) {
        #[derive(Clone, PartialEq, Eq, Hash)]
        enum Slot {
            Dir(String),
            Tunnel(TunnelKey),
        }
        enum Child {
            Dir(String, Vec<Row>),
            Tunnel(TunnelKey, Vec<Row>, HashSet<String>),
            Leaf(Box<Row>),
        }
        let mut children: Vec<Child> = Vec::new();
        let mut slots: HashMap<Slot, usize> = HashMap::new();
        for mut row in rows {
            row.depth = depth + 1;
            if let Some(key) = tunnel_key(&row, favorites) {
                let slot = Slot::Tunnel(key.clone());
                let ix = *slots.entry(slot).or_insert_with(|| {
                    children.push(Child::Tunnel(key.clone(), Vec::new(), HashSet::new()));
                    children.len() - 1
                });
                if let Child::Tunnel(_, members, ids) = &mut children[ix] {
                    ids.insert(row.id.clone());
                    members.push(row);
                }
                continue;
            }
            if self.paths {
                let dir = directories(&row).nth(depth).map(str::to_owned);
                if let Some(dir) = dir {
                    let slot = Slot::Dir(dir.clone());
                    let ix = *slots.entry(slot).or_insert_with(|| {
                        children.push(Child::Dir(dir.clone(), Vec::new()));
                        children.len() - 1
                    });
                    if let Child::Dir(_, members) = &mut children[ix] {
                        members.push(row);
                    }
                    continue;
                }
            }
            children.push(Child::Leaf(Box::new(row)));
        }
        for child in children {
            match child {
                Child::Dir(dir, rows) => {
                    self.branch(host, &dir, rows, depth + 1, favorites, out);
                }
                Child::Tunnel(key, members, ids) => {
                    self.emit_tunnel_bucket(host, key, members, ids.len(), depth, out);
                }
                Child::Leaf(row) => out.push(*row),
            }
        }
    }

    fn emit_tunnel_bucket(
        &mut self,
        host: &str,
        key: TunnelKey,
        members: Vec<Row>,
        distinct: usize,
        depth: usize,
        out: &mut Vec<Row>,
    ) {
        if members.is_empty() {
            return;
        }
        // A lone distinct ID is a real session row (or rows), not an empty
        // shell group.
        if distinct <= 1 {
            for mut row in members {
                row.depth = depth + 1;
                out.push(row);
            }
            return;
        }
        let group_key = GroupKey::Tunnel(key.clone());
        let since = *self.since.entry(group_key.clone()).or_insert(self.epoch);
        let folded = !self.expanded.contains(&group_key);
        let added = distinct_new_count(&members, &self.arrivals, since);
        let earliest_start = members
            .iter()
            .map(|row| row.start_time)
            .min()
            .unwrap_or_default();
        let latest_start = members
            .iter()
            .map(|row| row.start_time)
            .max()
            .unwrap_or_default();
        let classes: Vec<StatusClass> = members.iter().filter_map(Row::tunnel_status).collect();
        let status = super::status::bucket_status(&classes);
        let response_code = members
            .first()
            .and_then(|first| first.status_code)
            .filter(|code| members.iter().all(|row| row.status_code == Some(*code)));
        let unknown_source =
            key.app.is_none() || (key.source == TunnelSource::Tunnel && key.device.is_none());
        out.push(Row {
            id: group_key.id(),
            record_type: "Group".into(),
            group: Some(group_key),
            title: key.authority(),
            host: Some(host.to_owned()),
            depth: depth + 1,
            count: distinct,
            added,
            bucket: Some(TunnelBucketInfo {
                state: key.state,
                status,
                response_code,
                earliest_start,
                latest_start,
                unknown_source,
            }),
            ..Default::default()
        });
        if folded {
            return;
        }
        for mut row in members {
            row.depth = depth + 2;
            out.push(row);
        }
    }
}

fn distinct_count(rows: &[Row]) -> usize {
    let mut seen = HashSet::with_capacity(rows.len());
    rows.iter()
        .filter(|row| seen.insert(row.id.as_str()))
        .count()
}

fn distinct_new_count(rows: &[Row], arrivals: &HashMap<String, u64>, since: u64) -> usize {
    let mut seen = HashSet::with_capacity(rows.len());
    rows.iter()
        .filter(|row| {
            seen.insert(row.id.as_str()) && arrivals.get(&row.id).is_some_and(|at| *at > since)
        })
        .count()
}

/// Integration point for the shared status table (#355). Bucket keys depend
/// only on this terminal classification, never on presentation labels or
/// ordinary response headers. Pending Accepted, HAR imports and ordinary HTTP
/// rows (including HTTP 525) return `None`.
pub(super) fn classify_tunnel(row: &Row) -> Option<StatusKind> {
    row.tunnel_status().map(|status| status.kind)
}

/// Parse the original CONNECT URI authority for the destination port. Missing
/// or malformed authority/host keeps the row as an individual session.
fn parse_connect_authority(uri: &str) -> Option<(String, u16)> {
    let (_, rest) = uri.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if authority.is_empty() {
        return None;
    }
    let (host_raw, port_raw) = if let Some(rest) = authority.strip_prefix('[') {
        let (addr, suffix) = rest.split_once(']')?;
        let port = suffix.strip_prefix(':')?;
        (addr, port)
    } else {
        let (host, port) = authority.rsplit_once(':')?;
        if host.is_empty() || host.contains(':') {
            return None;
        }
        (host, port)
    };
    if port_raw.is_empty() || !port_raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let port: u16 = port_raw.parse().ok()?;
    let host = proxy::mitm_policy::normalize_host(host_raw)?;
    Some((host, port))
}

/// Only native, recognizable, finished CONNECT rows are eligible for a tree
/// bucket. Pending, HAR imports, RAW/UDP, placeholder targets and ordinary
/// leaves stay individual rows.
pub(super) fn tunnel_key(row: &Row, favorites: &HashSet<String>) -> Option<TunnelKey> {
    if row.record_type != "Proxy" || row.capture.is_some() {
        return None;
    }
    if row.method.as_deref() != Some("CONNECT") {
        return None;
    }
    if row.tags.iter().any(|tag| tag == "har-import") {
        return None;
    }
    let state = classify_tunnel(row)?;
    let host = host_key(row);
    if host == "—" {
        return None;
    }
    let (uri_host, port) = parse_connect_authority(row.url.as_deref()?)?;
    if uri_host != host {
        return None;
    }
    Some(TunnelKey {
        host: uri_host,
        port,
        state,
        source: if row.tunnel {
            TunnelSource::Tunnel
        } else {
            TunnelSource::Local
        },
        device: row.device_id.clone().filter(|value| !value.is_empty()),
        app: row.app_id.clone().filter(|value| !value.is_empty()),
        favorite: favorites.contains(&row.id),
    })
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

#[cfg(test)]
mod host_display_title_tests {
    use super::Tree;

    fn assert_literal_distinguishers(hosts: &[&str], fragments: &[&str]) {
        let titles = Tree::host_display_title_candidates(hosts.iter().copied());
        for (host, fragment) in hosts.iter().zip(fragments) {
            let candidates = &titles[*host].literal;
            assert_eq!(candidates.first().map(String::as_str), Some(*host));
            assert!(
                candidates.iter().any(|candidate| {
                    candidate.contains('…')
                        && candidate.contains(*fragment)
                        && candidate.chars().count() <= 16
                }),
                "{host:?} has no compact, unique ellipsized literal fragment containing {fragment:?}: {candidates:?}"
            );
            for other in hosts.iter().filter(|other| *other != host) {
                assert!(
                    candidates
                        .iter()
                        .all(|candidate| !titles[*other].literal.contains(candidate)),
                    "{host:?} and {other:?} share a visible title candidate"
                );
            }
            assert!(
                !candidates
                    .iter()
                    .any(|candidate| candidate.starts_with('#'))
            );
        }
    }

    #[test]
    fn host_titles_keep_literal_fragments_for_prefix_suffix_and_middle_differences() {
        assert_literal_distinguishers(
            &[
                "shared-very-long-prefix-alpha.example.test",
                "shared-very-long-prefix-beta.example.test",
            ],
            &["alpha", "beta"],
        );
        assert_literal_distinguishers(
            &[
                "alpha.shared-middle-and-long-suffix.example.test",
                "beta.shared-middle-and-long-suffix.example.test",
            ],
            &["alpha", "beta"],
        );
        assert_literal_distinguishers(
            &[
                "api.internal.node-7.shared-and-long.example.test",
                "api.internal.node-8.shared-and-long.example.test",
            ],
            &["node-7", "node-8"],
        );
    }

    #[test]
    fn host_titles_keep_short_names_full_and_grapheme_safe() {
        let short = Tree::host_display_title_candidates(["short.test"]);
        assert_eq!(short["short.test"].literal.first().unwrap(), "short.test");

        let single_long = "one-extremely-long-label-with-no-dns-suffix";
        let single = Tree::host_display_title_candidates([single_long]);
        assert_eq!(single[single_long].literal.first().unwrap(), single_long);

        let idn = Tree::host_display_title_candidates([
            "bücher.example.test",
            "xn--bcher-kva.example.test",
        ]);
        assert!(
            idn["bücher.example.test"]
                .literal
                .contains(&"bücher.example.test".to_owned())
        );
        assert!(
            idn["xn--bcher-kva.example.test"]
                .literal
                .contains(&"xn--bcher-kva.example.test".to_owned())
        );

        let grapheme = "e\u{301}x-long.example.test";
        let unicode = Tree::host_display_title_candidates([grapheme]);
        for candidate in &unicode[grapheme].literal {
            assert!(!candidate.starts_with('\u{301}'));
        }
        let ipv6 = Tree::host_display_title_candidates(["[2001:db8::1]"]);
        assert_eq!(
            ipv6["[2001:db8::1]"].literal.first().unwrap(),
            "[2001:db8::1]"
        );
    }

    #[test]
    fn unrelated_host_does_not_change_existing_title_candidates() {
        let hosts = [
            "shared-very-long-prefix-alpha.example.test",
            "shared-very-long-prefix-beta.example.test",
        ];
        let before = Tree::host_display_title_candidates(hosts);
        let after = Tree::host_display_title_candidates([hosts[0], hosts[1], "qqq.qqq"]);
        for host in hosts {
            assert_eq!(before[host].literal, after[host].literal);
        }
    }
}
