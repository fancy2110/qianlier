//! Deterministic contract tests for the tree projection, key spaces and
//! folding behavior (review #03, #04, #06, #12).
use super::filters::Filters;
use super::tree::{
    GroupKey, Tree, TunnelKey, TunnelSource, classify_tunnel, directories, tunnel_key,
};
use super::{Inspector, Projection, Row, project};
use proxy::InspectionMode;
use qianlier::model::status::{ConnectionStage, StatusKind};
use std::collections::HashSet;
use std::sync::Arc;

fn connect_uri(
    id: &str,
    host: Option<&str>,
    uri: &str,
    inspection: Option<InspectionMode>,
    status: u16,
    start: u64,
) -> Row {
    // Mirrors the native stage extraction from the shared status table:
    // only trusted native evidence determines the finished CONNECT state.
    let connection_stage = match (inspection, status) {
        (Some(InspectionMode::HttpsMitm), _) => ConnectionStage::ConnectDecrypted,
        (Some(InspectionMode::TlsPassthrough), _) => ConnectionStage::ConnectPassthrough,
        (None, 200) => ConnectionStage::ConnectAccepted,
        (None, 525) => ConnectionStage::ConnectClientTlsFailed,
        _ => ConnectionStage::None,
    };
    Row {
        id: id.into(),
        record_type: "Proxy".into(),
        method: Some("CONNECT".into()),
        title: host.unwrap_or("").into(),
        url: Some(uri.into()),
        path: Some(String::new()),
        status_code: Some(status),
        host: host.map(str::to_owned),
        inspection,
        connection_stage,
        protocol: "HTTPS".into(),
        start_time: start,
        ..Default::default()
    }
}

fn connect(
    id: &str,
    host: &str,
    port: u16,
    inspection: Option<InspectionMode>,
    status: u16,
    start: u64,
) -> Row {
    let authority = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    connect_uri(
        id,
        Some(host),
        &format!("https://{authority}"),
        inspection,
        status,
        start,
    )
}

fn failed(id: &str, host: &str, port: u16, start: u64) -> Row {
    connect(id, host, port, None, 525, start)
}

fn passthrough(id: &str, host: &str, port: u16, start: u64) -> Row {
    connect(
        id,
        host,
        port,
        Some(InspectionMode::TlsPassthrough),
        200,
        start,
    )
}

fn decrypted(id: &str, host: &str, port: u16, start: u64) -> Row {
    connect(id, host, port, Some(InspectionMode::HttpsMitm), 200, start)
}

fn dial_failed(id: &str, host: &str, port: u16, start: u64) -> Row {
    let mut row = passthrough(id, host, port, start);
    row.tunnel_error = true;
    row.connection_stage = ConnectionStage::ConnectDialFailed;
    row
}

fn get(id: &str, host: &str, path: &str, status: u16, start: u64) -> Row {
    Row {
        id: id.into(),
        record_type: "Proxy".into(),
        method: Some("GET".into()),
        title: host.into(),
        url: Some(format!("https://{host}{path}")),
        path: Some(path.into()),
        status_code: Some(status),
        host: Some(host.into()),
        protocol: "HTTPS".into(),
        start_time: start,
        ..Default::default()
    }
}

fn filters_with_favorites(ids: &[&str]) -> Filters {
    let mut filters = Filters::default();
    filters.favorites = Arc::new(ids.iter().map(|id| (*id).to_owned()).collect());
    filters
}

fn project_tree(rows: Vec<Row>, tree: Tree, filters: &Filters, query: &str) -> Projection {
    project(rows, false, query.into(), true, tree, filters, None)
}

fn tunnel_key_of(row: &Row) -> Option<&TunnelKey> {
    match row.group_key() {
        Some(GroupKey::Tunnel(key)) => Some(key),
        _ => None,
    }
}

fn group_key<F>(rows: &[Row], predicate: F) -> GroupKey
where
    F: Fn(&GroupKey) -> bool,
{
    rows.iter()
        .find_map(|row| row.group_key().filter(|key| predicate(key)).cloned())
        .expect("matching group key")
}

fn entity_ids(rows: &[Row]) -> Vec<String> {
    rows.iter()
        .filter(|row| row.is_entity())
        .map(|row| row.id.clone())
        .collect()
}

fn expand(projection: &Projection, key: &GroupKey) -> Tree {
    let mut groups = projection.groups.clone();
    groups.toggle(key.clone());
    groups
}

#[test]
fn directories_keep_encoding_depth_and_slash_boundaries() {
    let dirs = |path: &str| {
        let row = Row {
            method: Some("GET".into()),
            path: Some(path.into()),
            ..Default::default()
        };
        directories(&row).map(str::to_owned).collect::<Vec<_>>()
    };
    assert!(dirs("/a").is_empty());
    assert_eq!(dirs("/a/"), vec!["/a"]);
    assert_eq!(dirs("/a/b"), vec!["/a"]);
    assert_eq!(dirs("/a/b/"), vec!["/a", "/a/b"]);
    // Consecutive slashes stop further splitting so distinct paths never merge.
    assert_eq!(dirs("/a//b/c"), vec!["/a"]);
    assert!(dirs("//a/b").is_empty());
    // Query and fragment end the path; escaped slashes remain encoded.
    assert_eq!(dirs("/a/b?x=/c/d#e/f"), vec!["/a"]);
    assert!(dirs("/a?x#y").is_empty());
    assert_eq!(dirs("/a%2Fb/c"), vec!["/a%2Fb"]);
    // Five directory levels only; deeper segments stay in the leaf path.
    let deep = "/中文/文档/路径/第五层/第六层/第七层";
    assert_eq!(
        dirs(deep),
        vec![
            "/中文",
            "/中文/文档",
            "/中文/文档/路径",
            "/中文/文档/路径/第五层",
            "/中文/文档/路径/第五层/第六层",
        ]
    );
    let mixed = "/api/中文/v1/深层/第六层/第七层";
    assert_eq!(
        dirs(mixed),
        vec![
            "/api",
            "/api/中文",
            "/api/中文/v1",
            "/api/中文/v1/深层",
            "/api/中文/v1/深层/第六层"
        ]
    );
    // 512-byte limit: a separator whose prefix is 512 bytes is included;
    // one at 513 bytes is not, and the remaining path is preserved in the leaf.
    let at_limit = format!("/{}/tail", "a".repeat(511));
    let first_dir = dirs(&at_limit);
    assert_eq!(first_dir.len(), 1);
    assert_eq!(first_dir[0].len(), 512);
    let past_limit = format!("/{}/tail", "a".repeat(512));
    assert!(dirs(&past_limit).is_empty());
    // Multi-byte segments near the limit must not slice inside a code point.
    let multibyte = format!("/{}/tail", "中".repeat(171));
    assert!(dirs(&multibyte).is_empty());
    let multibyte_inside = format!("/{}/tail", "中".repeat(170));
    assert_eq!(dirs(&multibyte_inside).len(), 1);
}

#[test]
fn deep_paths_group_five_levels_and_preserve_the_remaining_leaf_path() {
    let path = "/中文/文档/路径/第五层/第六层/第七层";
    let row = get("deep", "deep.example.test", path, 200, 10);
    let projection = project_tree(vec![row], Tree::default(), &Filters::default(), "");
    assert_eq!(projection.matched, 1);
    // Host + five directories + leaf.
    assert_eq!(projection.rows.len(), 7);
    let groups: Vec<_> = projection
        .rows
        .iter()
        .filter_map(|row| match row.group_key() {
            Some(GroupKey::Path { prefix, .. }) => Some((row.depth, prefix.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        groups,
        vec![
            (1, "/中文"),
            (2, "/中文/文档"),
            (3, "/中文/文档/路径"),
            (4, "/中文/文档/路径/第五层"),
            (5, "/中文/文档/路径/第五层/第六层"),
        ]
    );
    let leaf = projection
        .rows
        .iter()
        .find(|row| row.is_entity())
        .expect("leaf");
    assert_eq!(leaf.id, "deep");
    assert_eq!(leaf.depth, 6);
    assert_eq!(leaf.path.as_deref(), Some(path));

    // Disabling path grouping keeps the host group and the real leaf only.
    let groups = Tree {
        paths: false,
        ..Default::default()
    };
    let projection = project_tree(
        vec![get("deep", "deep.example.test", path, 200, 10)],
        groups,
        &Filters::default(),
        "",
    );
    assert_eq!(projection.rows.len(), 2);
    assert!(projection.rows[0].is_group());
    assert!(projection.rows[1].is_entity());
}

#[test]
fn connect_buckets_keep_first_slot_member_order_and_time_range() {
    // Newest-first window order is A1, B1, A2.
    let rows = vec![
        failed("a1", "example.com", 443, 300),
        failed("b1", "example.com", 8443, 200),
        failed("a2", "example.com", 443, 100),
    ];
    let projection = project_tree(rows.clone(), Tree::default(), &Filters::default(), "");
    let host_key = GroupKey::Host("example.com".into());
    let bucket_key = group_key(
        &projection.rows,
        |key| matches!(key, GroupKey::Tunnel(key) if key.port == 443),
    );
    // Host group, A×2 group occupying the first member's slot, then B's
    // single instance (no empty shell group for one member).
    assert_eq!(projection.rows.len(), 3);
    assert_eq!(projection.rows[0].group_key(), Some(&host_key));
    let bucket = &projection.rows[1];
    assert_eq!(bucket.group_key(), Some(&bucket_key));
    assert_eq!(bucket.record_type, "Group");
    assert_eq!(bucket.title, "example.com:443");
    assert_eq!(bucket.count, 2);
    assert_eq!(bucket.added, 0);
    let info = bucket.bucket.as_ref().expect("bucket info");
    assert_eq!(info.state, StatusKind::ConnectClientTlsFailed);
    assert_eq!(info.earliest_start, 100);
    assert_eq!(info.latest_start, 300);
    assert_eq!(
        info.status.map(|status| status.kind),
        Some(StatusKind::ConnectClientTlsFailed)
    );
    assert_eq!(projection.rows[2].id, "b1");
    assert!(projection.rows[2].is_entity());

    let expanded = project_tree(
        rows,
        expand(&projection, &bucket_key),
        &Filters::default(),
        "",
    );
    let ids: Vec<_> = entity_ids(&expanded.rows);
    assert_eq!(ids, vec!["a1", "a2", "b1"]);
    assert_eq!(
        expanded.rows[1].group_key(),
        Some(&bucket_key),
        "bucket stays at the first member's position"
    );
    assert_eq!(expanded.rows[2].depth, 2);
    assert_eq!(expanded.rows[3].depth, 2);
}

#[test]
fn connect_buckets_normalize_hosts_ports_and_ipv6() {
    let rows = vec![
        failed("dot", "Example.COM.", 443, 600),
        failed("plain", "example.com", 443, 500),
        failed("alt1", "example.com", 8443, 400),
        failed("alt2", "example.com", 8443, 300),
        failed("v6a", "2001:DB8::1", 443, 200),
        failed("v6b", "2001:db8::1", 443, 100),
    ];
    let projection = project_tree(rows.clone(), Tree::default(), &Filters::default(), "");
    let groups: Vec<_> = projection
        .rows
        .iter()
        .filter_map(|row| tunnel_key_of(row).map(|key| (key.clone(), row.title.clone(), row.count)))
        .collect();
    assert_eq!(groups.len(), 3);
    let by_port = |port: u16| {
        groups
            .iter()
            .find(|(key, _, _)| key.port == port && key.host == "example.com")
            .expect("example host bucket")
    };
    let (_, title, count) = by_port(443);
    assert_eq!((title.as_str(), *count), ("example.com:443", 2));
    let (_, title, count) = by_port(8443);
    assert_eq!((title.as_str(), *count), ("example.com:8443", 2));
    let (key, title, count) = groups
        .iter()
        .find(|(key, _, _)| key.host == "2001:db8::1")
        .expect("ipv6 bucket");
    assert_eq!(key.port, 443);
    assert_eq!((title.as_str(), *count), ("[2001:db8::1]:443", 2));

    // Same host and port but a different terminal state stays separate.
    let mixed = vec![
        failed("f1", "state.test", 443, 200),
        failed("f2", "state.test", 443, 100),
        passthrough("p1", "state.test", 443, 50),
        passthrough("p2", "state.test", 443, 40),
        dial_failed("d1", "state.test", 443, 30),
        dial_failed("d2", "state.test", 443, 20),
        decrypted("m1", "state.test", 443, 10),
        decrypted("m2", "state.test", 443, 5),
    ];
    let projection = project_tree(mixed, Tree::default(), &Filters::default(), "");
    let states: Vec<_> = projection
        .rows
        .iter()
        .filter_map(|row| tunnel_key_of(row).map(|key| (key.state, key.port)))
        .collect();
    assert_eq!(states.len(), 4);
    for state in [
        StatusKind::ConnectClientTlsFailed,
        StatusKind::ConnectPassthrough,
        StatusKind::ConnectDialFailed,
        StatusKind::ConnectDecrypted,
    ] {
        assert!(states.contains(&(state, 443)), "{state:?}");
    }
}

#[test]
fn connect_buckets_partition_by_source_device_app_and_favorite() {
    let mut a1 = failed("a1", "apps.test", 443, 900);
    a1.app_id = Some("app.a".into());
    let mut a2 = failed("a2", "apps.test", 443, 890);
    a2.app_id = Some("app.a".into());
    let mut b1 = failed("b1", "apps.test", 443, 880);
    b1.app_id = Some("app.b".into());
    let mut b2 = failed("b2", "apps.test", 443, 870);
    b2.app_id = Some("app.b".into());
    let mut t1 = failed("t1", "apps.test", 443, 860);
    t1.tunnel = true;
    t1.device_id = Some("dev-1".into());
    t1.app_id = Some("app.a".into());
    let mut t2 = failed("t2", "apps.test", 443, 850);
    t2.tunnel = true;
    t2.device_id = Some("dev-1".into());
    t2.app_id = Some("app.a".into());
    let mut u1 = failed("u1", "apps.test", 443, 840);
    u1.tunnel = true;
    u1.device_id = Some("dev-2".into());
    u1.app_id = Some("app.a".into());
    let mut u2 = failed("u2", "apps.test", 443, 830);
    u2.tunnel = true;
    u2.device_id = Some("dev-2".into());
    u2.app_id = Some("app.a".into());
    let mut n1 = failed("n1", "apps.test", 443, 820);
    n1.app_id = None;
    let mut n2 = failed("n2", "apps.test", 443, 810);
    n2.app_id = None;

    let rows = vec![a1, a2, b1, b2, t1, t2, u1, u2, n1, n2];
    let projection = project_tree(rows.clone(), Tree::default(), &Filters::default(), "");
    let keys: Vec<_> = projection
        .rows
        .iter()
        .filter_map(|row| tunnel_key_of(row).cloned())
        .collect();
    assert_eq!(keys.len(), 5, "app, device, source and unknown partitions");
    let find = |source: TunnelSource, device: Option<&str>, app: Option<&str>| {
        keys.iter()
            .find(|key| {
                key.source == source && key.device.as_deref() == device && key.app.as_deref() == app
            })
            .cloned()
            .expect("partition key")
    };
    let local_a = find(TunnelSource::Local, None, Some("app.a"));
    assert_eq!(local_a.port, 443);
    let local_b = find(TunnelSource::Local, None, Some("app.b"));
    assert_ne!(local_a, local_b);
    let tunnel_1 = find(TunnelSource::Tunnel, Some("dev-1"), Some("app.a"));
    let tunnel_2 = find(TunnelSource::Tunnel, Some("dev-2"), Some("app.a"));
    assert_ne!(tunnel_1, tunnel_2);
    assert_ne!(tunnel_1, local_a);
    let unknown = find(TunnelSource::Local, None, None);
    let unknown_group = projection
        .rows
        .iter()
        .find(|row| tunnel_key_of(row) == Some(&unknown))
        .expect("unknown source group");
    assert!(
        unknown_group
            .bucket
            .as_ref()
            .is_some_and(|info| info.unknown_source),
        "unknown attribution is explicit, never inferred as one client"
    );

    // Favorite partition: favorited and plain rows never share a bucket; the
    // pinned favorite sorts first even when older.
    let f1 = failed("f1", "fav.test", 443, 10);
    let f2 = failed("f2", "fav.test", 443, 20);
    let filters = filters_with_favorites(&["f1"]);
    let projection = project_tree(vec![f1.clone(), f2.clone()], Tree::default(), &filters, "");
    let ids = entity_ids(&projection.rows);
    assert_eq!(ids, vec!["f1", "f2"], "favorite is pinned and partitioned");
    assert!(
        projection
            .rows
            .iter()
            .all(|row| !row.is_group() || row.depth == 0)
    );

    // Unfavoriting merges them back into one default-folded bucket.
    let projection = project_tree(vec![f1, f2], projection.groups, &Filters::default(), "");
    let bucket = projection
        .rows
        .iter()
        .find(|row| tunnel_key_of(row).is_some())
        .expect("merged bucket");
    assert_eq!(bucket.count, 2);
}

#[test]
fn connect_buckets_exclude_pending_har_raw_udp_placeholder_and_plain_leaves() {
    let pending = connect("pending", "pending.test", 443, None, 200, 900);
    let mut har = connect("har", "har.test", 443, None, 525, 890);
    har.tags = vec!["har-import".into()];
    let raw = connect(
        "raw",
        "raw.test",
        443,
        Some(InspectionMode::RawTcp),
        200,
        880,
    );
    let udp = connect(
        "udp",
        "udp.test",
        443,
        Some(InspectionMode::UdpUnsupported),
        200,
        870,
    );
    let placeholder = Row {
        id: "placeholder".into(),
        record_type: "Proxy".into(),
        method: Some("TUNNEL".into()),
        title: "tls-tunnel".into(),
        url: Some("tls-tunnel:443".into()),
        path: Some("/".into()),
        status_code: Some(200),
        host: Some("tls-tunnel".into()),
        inspection: Some(InspectionMode::TlsPassthrough),
        start_time: 860,
        ..Default::default()
    };
    let root = get("root", "plain.test", "/", 200, 850);
    let http_525 = get("http525", "plain.test", "/failure", 525, 840);
    let repeat_a = get("repeat-a", "repeat.test", "/same", 200, 830);
    let repeat_b = get("repeat-b", "repeat.test", "/same", 200, 820);
    let rows = vec![
        pending,
        har,
        raw,
        udp,
        placeholder,
        root,
        http_525,
        repeat_a,
        repeat_b,
    ];
    let projection = project_tree(rows, Tree::default(), &Filters::default(), "");
    assert_eq!(projection.matched, 9);
    let ids = entity_ids(&projection.rows);
    assert_eq!(
        ids.len(),
        9,
        "every excluded row stays an individual instance"
    );
    for id in [
        "pending",
        "har",
        "raw",
        "udp",
        "placeholder",
        "root",
        "http525",
        "repeat-a",
        "repeat-b",
    ] {
        assert!(ids.iter().any(|value| value == id), "{id}");
    }
    assert!(
        projection
            .rows
            .iter()
            .all(|row| tunnel_key_of(row).is_none()),
        "no excluded record creates a tunnel bucket"
    );
}

#[test]
fn empty_or_unreliable_authority_keeps_single_rows() {
    let rows = vec![
        connect_uri(
            "empty-host",
            None,
            "https://example.test:443",
            None,
            525,
            400,
        ),
        connect_uri("empty-uri-host", Some(""), "https://:443", None, 525, 300),
        connect_uri(
            "mismatch-1",
            Some("a.test"),
            "https://b.test:443",
            None,
            525,
            200,
        ),
        connect_uri(
            "mismatch-2",
            Some("a.test"),
            "https://b.test:443",
            None,
            525,
            100,
        ),
        connect_uri(
            "missing-port-1",
            Some("a.test"),
            "https://a.test",
            None,
            525,
            90,
        ),
        connect_uri(
            "missing-port-2",
            Some("a.test"),
            "https://a.test",
            None,
            525,
            80,
        ),
    ];
    let projection = project_tree(rows, Tree::default(), &Filters::default(), "");
    assert_eq!(projection.matched, 6);
    assert_eq!(entity_ids(&projection.rows).len(), 6);
    assert!(
        projection
            .rows
            .iter()
            .all(|row| tunnel_key_of(row).is_none())
    );
}

#[test]
fn tree_buckets_use_the_shared_native_status_table_not_headers_or_legacy_flags() {
    // Ordinary HTTP 525 (for example a HAR-imported CONNECT without native
    // timing evidence) is a generic server error, never a local TLS bucket.
    let ordinary_525 = |id: &str, start: u64| {
        let mut row = connect_uri(
            id,
            Some("plain.test"),
            "https://plain.test:443",
            None,
            525,
            start,
        );
        row.connection_stage = ConnectionStage::None;
        row
    };
    // A HAR summary keeps inspection/path/status fields but loses the native
    // connection stage; it must stay an individual leaf too.
    let inspection_only = |id: &str, inspection: InspectionMode, start: u64| {
        let mut row = connect_uri(
            id,
            Some("har.test"),
            "https://har.test:443",
            Some(inspection),
            200,
            start,
        );
        row.connection_stage = ConnectionStage::None;
        row
    };
    // Pending Accepted rows are native but not finished; they never bucket.
    let pending = |id: &str, start: u64| {
        let mut row = connect_uri(
            id,
            Some("pending.test"),
            "https://pending.test:443",
            None,
            200,
            start,
        );
        row.connection_stage = ConnectionStage::ConnectAccepted;
        row
    };
    let rows = vec![
        ordinary_525("ordinary-1", 100),
        ordinary_525("ordinary-2", 90),
        inspection_only("har-decrypted-1", InspectionMode::HttpsMitm, 80),
        inspection_only("har-decrypted-2", InspectionMode::HttpsMitm, 70),
        inspection_only("har-passthrough-1", InspectionMode::TlsPassthrough, 60),
        inspection_only("har-passthrough-2", InspectionMode::TlsPassthrough, 50),
        pending("pending-1", 40),
        pending("pending-2", 30),
    ];
    let projection = project_tree(rows, Tree::default(), &Filters::default(), "");
    assert_eq!(entity_ids(&projection.rows).len(), 8);
    assert!(
        projection
            .rows
            .iter()
            .all(|row| tunnel_key_of(row).is_none()),
        "only finished native CONNECT stages from the shared table form buckets"
    );
    for row in &projection.rows {
        assert_eq!(
            classify_tunnel(row),
            None,
            "excluded row must not classify as a tunnel terminal"
        );
    }

    // The same rows with native stage evidence from the shared table bucket.
    let native = vec![
        failed("native-1", "native.test", 443, 20),
        failed("native-2", "native.test", 443, 10),
    ];
    let projection = project_tree(native, Tree::default(), &Filters::default(), "");
    let bucket = projection
        .rows
        .iter()
        .find(|row| tunnel_key_of(row).is_some())
        .expect("native failure bucket");
    assert_eq!(bucket.count, 2);
    assert_eq!(
        bucket.bucket.as_ref().map(|info| info.state),
        Some(StatusKind::ConnectClientTlsFailed)
    );
}

#[test]
fn failed_bucket_plus_passthrough_instance_and_common_failure_stage() {
    let mut rows: Vec<Row> = (0..41)
        .map(|ix| failed(&format!("fail-{ix}"), "burst.test", 443, 1000 + ix as u64))
        .collect();
    rows.push(passthrough("pass", "burst.test", 443, 1));
    let projection = project_tree(rows.clone(), Tree::default(), &Filters::default(), "");
    assert_eq!(projection.matched, 42);
    assert_eq!(projection.rows.len(), 3);
    let bucket = projection
        .rows
        .iter()
        .find(|row| tunnel_key_of(row).is_some())
        .expect("failed bucket");
    assert_eq!(bucket.count, 41);
    assert_eq!(bucket.added, 0);
    assert_eq!(bucket.title, "burst.test:443");
    let info = bucket.bucket.as_ref().expect("bucket info");
    assert_eq!(info.state, StatusKind::ConnectClientTlsFailed);
    assert_eq!(info.earliest_start, 1000);
    assert_eq!(info.latest_start, 1040);
    let instance = projection
        .rows
        .iter()
        .find(|row| row.is_entity())
        .expect("passthrough instance");
    assert_eq!(instance.id, "pass");
    assert_eq!(
        instance.depth, 1,
        "single instance stays a leaf, not a shell group"
    );

    // The shared status table partitions failure causes into separate
    // buckets; each bucket exposes only the stage shared by all its members
    // instead of copying one member's cause onto the other.
    let mixed = project_tree(
        vec![
            failed("r1", "reasons.test", 443, 20),
            failed("r2", "reasons.test", 443, 15),
            dial_failed("d1", "reasons.test", 443, 10),
            dial_failed("d2", "reasons.test", 443, 5),
        ],
        Tree::default(),
        &Filters::default(),
        "",
    );
    let mut buckets: Vec<_> = mixed
        .rows
        .iter()
        .filter_map(|row| row.bucket.as_ref())
        .collect();
    buckets.sort_by_key(|info| info.state == StatusKind::ConnectClientTlsFailed);
    assert_eq!(buckets.len(), 2);
    let tls = buckets
        .iter()
        .find(|info| info.state == StatusKind::ConnectClientTlsFailed)
        .expect("TLS failure bucket");
    assert_eq!(
        tls.status.map(|status| status.kind),
        Some(StatusKind::ConnectClientTlsFailed)
    );
    let dial = buckets
        .iter()
        .find(|info| info.state == StatusKind::ConnectDialFailed)
        .expect("dial failure bucket");
    assert_eq!(
        dial.status.map(|status| status.kind),
        Some(StatusKind::ConnectDialFailed)
    );
    assert_eq!(
        dial.status.map(|status| status.code),
        Some(Some(200)),
        "dial failure keeps the 200 already sent for filters"
    );

    let mut uncertain_code = failed("u1", "uncertain.test", 443, 10);
    uncertain_code.status_code = Some(526);
    let uncertain = project_tree(
        vec![failed("u2", "uncertain.test", 443, 20), uncertain_code],
        Tree::default(),
        &Filters::default(),
        "",
    );
    let uncertain_bucket = uncertain
        .rows
        .iter()
        .find(|row| tunnel_key_of(row).is_some())
        .expect("same-stage bucket with differing response codes");
    assert_eq!(uncertain_bucket.count, 2);
    assert_eq!(
        uncertain_bucket
            .bucket
            .as_ref()
            .and_then(|info| info.status)
            .and_then(|status| status.code),
        None,
        "classification status has no common code for differing evidence"
    );
    assert_eq!(
        uncertain_bucket
            .bucket
            .as_ref()
            .and_then(|info| info.response_code),
        None,
        "the group must not show a code when raw records disagree"
    );

    let mut missing = failed("missing", "missing.test", 443, 20);
    missing.status_code = None;
    let missing_bucket = project_tree(
        vec![missing, failed("present", "missing.test", 443, 10)],
        Tree::default(),
        &Filters::default(),
        "",
    );
    let missing_bucket = missing_bucket
        .rows
        .iter()
        .find_map(|row| row.bucket.as_ref())
        .unwrap();
    assert_eq!(missing_bucket.status.map(|status| status.code), Some(None));
    assert_eq!(
        missing_bucket.response_code, None,
        "partial raw codes stay hidden"
    );

    let mut absent_a = failed("absent-a", "absent.test", 443, 20);
    absent_a.status_code = None;
    let mut absent_b = failed("absent-b", "absent.test", 443, 10);
    absent_b.status_code = None;
    let absent = project_tree(
        vec![absent_a, absent_b],
        Tree::default(),
        &Filters::default(),
        "",
    );
    let absent = absent
        .rows
        .iter()
        .find_map(|row| row.bucket.as_ref())
        .unwrap();
    assert_eq!(absent.status.map(|status| status.code), Some(None));
    assert_eq!(
        absent.response_code, None,
        "classification fallback is not a response"
    );

    let same = project_tree(
        vec![
            failed("same-a", "same.test", 443, 20),
            failed("same-b", "same.test", 443, 10),
        ],
        Tree::default(),
        &Filters::default(),
        "",
    );
    let same = same
        .rows
        .iter()
        .find_map(|row| row.bucket.as_ref())
        .unwrap();
    assert_eq!(
        same.response_code,
        Some(525),
        "matching real response codes remain visible"
    );
}

#[test]
fn tree_projection_preserves_list_timeline_stats_and_cap_quota() {
    let mut row = failed("row", "quota.test", 443, 10);
    row.response_size = Some(7);
    row.tunnel = true;
    let rows: Vec<Row> = (0..5001)
        .map(|ix| {
            let mut next = row.clone();
            next.id = format!("id-{ix}");
            next.start_time = 10_000 + ix as u64;
            next
        })
        .collect();

    let list = project(
        rows.clone(),
        false,
        String::new(),
        false,
        Tree::default(),
        &Filters::default(),
        None,
    );
    assert_eq!(list.matched, 5001);
    assert_eq!(list.rows.len(), 5000);
    assert_eq!(entity_ids(&list.rows).len(), 5000);
    assert!(list.rows.iter().all(|row| row.is_entity()));
    let list_ids = entity_ids(&list.rows);

    let folded = project_tree(rows.clone(), Tree::default(), &Filters::default(), "");
    assert_eq!(folded.matched, 5001);
    assert_eq!(folded.download, list.download);
    assert_eq!(folded.tunnel, list.tunnel);
    // Host group + folded tunnel bucket; headers do not consume the 5,000 quota.
    assert_eq!(folded.rows.len(), 2);
    let key = group_key(&folded.rows, |key| matches!(key, GroupKey::Tunnel(_)));
    let expanded = project_tree(rows, expand(&folded, &key), &Filters::default(), "");
    assert_eq!(expanded.matched, 5001);
    assert_eq!(expanded.download, list.download);
    assert_eq!(expanded.tunnel, list.tunnel);
    let expanded_ids = entity_ids(&expanded.rows);
    assert_eq!(expanded_ids.len(), 5000);
    assert_eq!(expanded_ids, list_ids);
    let bucket = expanded
        .rows
        .iter()
        .find(|row| tunnel_key_of(row).is_some())
        .expect("bucket");
    assert_eq!(bucket.count, 5000, "count is distinct IDs in the window");
    assert_eq!(expanded.rows.len(), 5002, "host + bucket + 5000 real rows");
}

#[test]
fn tunnel_bucket_fold_contract_first_formation_expand_new_and_recollapse() {
    let rows = vec![
        failed("a1", "fold.test", 443, 200),
        failed("a2", "fold.test", 443, 100),
    ];
    let first = project_tree(rows.clone(), Tree::default(), &Filters::default(), "");
    let key = group_key(&first.rows, |key| matches!(key, GroupKey::Tunnel(_)));
    let bucket = first
        .rows
        .iter()
        .find(|row| row.group_key() == Some(&key))
        .expect("bucket");
    assert_eq!(bucket.count, 2);
    assert_eq!(bucket.added, 0, "first formation baseline is zero");
    assert!(
        first
            .rows
            .iter()
            .all(|row| row.id != "a1" && row.id != "a2")
    );
    assert!(first.groups.is_folded(&key));

    // Explicit expansion persists across projections.
    let expanded = project_tree(rows.clone(), expand(&first, &key), &Filters::default(), "");
    assert!(expanded.rows.iter().any(|row| row.id == "a1"));
    assert!(expanded.rows.iter().any(|row| row.id == "a2"));
    assert!(!expanded.groups.is_folded(&key));
    let bucket = expanded
        .rows
        .iter()
        .find(|row| row.group_key() == Some(&key))
        .expect("bucket");
    assert_eq!(bucket.added, 0);

    // A real new ID arriving after expansion counts once, even while expanded.
    let mut with_new = rows.clone();
    with_new.push(failed("a3", "fold.test", 443, 300));
    let grown = project_tree(
        with_new.clone(),
        expanded.groups.clone(),
        &Filters::default(),
        "",
    );
    let bucket = grown
        .rows
        .iter()
        .find(|row| row.group_key() == Some(&key))
        .expect("bucket");
    assert_eq!(bucket.count, 3);
    assert_eq!(bucket.added, 1);
    assert_eq!(bucket.bucket.as_ref().expect("info").latest_start, 300);

    // Folding again resets the baseline.
    let mut refolded = grown.groups.clone();
    refolded.toggle(key.clone());
    let folded = project_tree(with_new.clone(), refolded, &Filters::default(), "");
    assert!(folded.groups.is_folded(&key));
    let bucket = folded
        .rows
        .iter()
        .find(|row| row.group_key() == Some(&key))
        .expect("bucket");
    assert_eq!(bucket.added, 0, "re-folding resets the new baseline");
    assert!(
        folded
            .rows
            .iter()
            .all(|row| row.id != "a1" && row.id != "a3")
    );

    let mut newer = with_new;
    newer.push(failed("a4", "fold.test", 443, 400));
    let folded_new = project_tree(newer, folded.groups, &Filters::default(), "");
    let bucket = folded_new
        .rows
        .iter()
        .find(|row| row.group_key() == Some(&key))
        .expect("bucket");
    assert_eq!(bucket.count, 4);
    assert_eq!(bucket.added, 1);
}

#[test]
fn old_ids_status_and_cold_hot_moves_do_not_count_as_new() {
    let pending = connect("same-id", "move.test", 443, None, 200, 100);
    let first = project_tree(
        vec![pending, failed("peer", "move.test", 443, 90)],
        Tree::default(),
        &Filters::default(),
        "",
    );
    // Pending row is observed but not bucketed; only one bucket member, so it
    // stays a single leaf.
    assert!(first.rows.iter().all(|row| tunnel_key_of(row).is_none()));

    let failed_row = failed("same-id", "move.test", 443, 100);
    let second = project_tree(
        vec![failed_row.clone(), failed("peer", "move.test", 443, 90)],
        first.groups,
        &Filters::default(),
        "",
    );
    let key = group_key(&second.rows, |key| matches!(key, GroupKey::Tunnel(_)));
    let bucket = second
        .rows
        .iter()
        .find(|row| row.group_key() == Some(&key))
        .expect("bucket");
    assert_eq!(bucket.count, 2);
    assert_eq!(bucket.added, 0, "Accepted -> 525 on the same ID is not new");

    // Moving the same IDs to cold summaries (different display source fields)
    // preserves the arrival identity and does not count them again.
    let mut cold_a = failed_row;
    cold_a.start_time = 100;
    cold_a.protocol = "HTTPS".into();
    let mut cold_peer = failed("peer", "move.test", 443, 90);
    cold_peer.start_time = 90;
    let moved = project_tree(
        vec![cold_a, cold_peer],
        second.groups.clone(),
        &Filters::default(),
        "",
    );
    let bucket = moved
        .rows
        .iter()
        .find(|row| row.group_key() == Some(&key))
        .expect("bucket");
    assert_eq!(bucket.added, 0);
    // The key is stable across projections with different counts and times.
    assert_eq!(
        bucket.group_key(),
        Some(&key),
        "key excludes counts, times and the first member ID"
    );

    // A genuinely new ID does increment.
    let mut third = vec![
        failed("same-id", "move.test", 443, 100),
        failed("peer", "move.test", 443, 90),
        failed("brand-new", "move.test", 443, 110),
    ];
    // Keep window order deterministic: newest first.
    third.sort_by_key(|row| std::cmp::Reverse(row.start_time));
    let grown = project_tree(third, moved.groups, &Filters::default(), "");
    let bucket = grown
        .rows
        .iter()
        .find(|row| row.group_key() == Some(&key))
        .expect("bucket");
    assert_eq!(bucket.added, 1);
}

#[test]
fn filter_zero_restore_pre_filter_arrivals_and_last_member_cleanup() {
    let rows = vec![
        failed("a1", "cleanup.test", 443, 200),
        failed("a2", "cleanup.test", 443, 100),
    ];
    let first = project_tree(rows.clone(), Tree::default(), &Filters::default(), "");
    let key = group_key(&first.rows, |key| matches!(key, GroupKey::Tunnel(_)));
    let expanded = project_tree(rows.clone(), expand(&first, &key), &Filters::default(), "");
    assert!(!expanded.groups.is_folded(&key));

    // Filter to zero: state survives because cleanup uses unfiltered members.
    let empty = project_tree(
        rows.clone(),
        expanded.groups.clone(),
        &Filters::default(),
        "no-such-match",
    );
    assert_eq!(empty.matched, 0);
    assert!(empty.rows.is_empty());
    assert!(empty.groups.expanded.contains(&key));
    assert!(!empty.groups.is_folded(&key));

    let restored = project_tree(rows.clone(), empty.groups, &Filters::default(), "");
    assert!(restored.rows.iter().any(|row| row.id == "a1"));
    assert!(!restored.groups.is_folded(&key));

    // IDs are observed before filtering: a new ID hidden by the filter still
    // counts as new once the filter is cleared.
    let mut with_new = rows.clone();
    with_new.push(failed("a3", "cleanup.test", 443, 300));
    let hidden = project_tree(
        with_new.clone(),
        restored.groups.clone(),
        &Filters::default(),
        "no-such-match",
    );
    let shown = project_tree(with_new, hidden.groups, &Filters::default(), "");
    let bucket = shown
        .rows
        .iter()
        .find(|row| row.group_key() == Some(&key))
        .expect("bucket");
    assert_eq!(bucket.added, 1);

    // Evicting the last unfiltered member releases the key state; a later
    // re-formation starts folded with a fresh zero baseline.
    let gone = project_tree(Vec::new(), shown.groups, &Filters::default(), "");
    assert!(!gone.groups.has_state());
    let again = project_tree(rows, gone.groups, &Filters::default(), "");
    assert!(again.groups.is_folded(&key));
    let bucket = again
        .rows
        .iter()
        .find(|row| row.group_key() == Some(&key))
        .expect("bucket");
    assert_eq!(bucket.added, 0);
}

#[test]
fn dataset_switch_and_clear_release_state_but_keep_path_preference() {
    assert!(Tree::default().paths, "path grouping defaults on");
    let mut groups = Tree {
        paths: false,
        ..Default::default()
    };
    groups.toggle(GroupKey::Host("example.test".into()));
    groups.toggle(GroupKey::Tunnel(TunnelKey {
        host: "example.test".into(),
        port: 443,
        state: StatusKind::ConnectClientTlsFailed,
        source: TunnelSource::Local,
        device: None,
        app: None,
        favorite: false,
    }));
    assert!(groups.has_state());
    groups.set_dataset(1);
    assert!(
        !groups.paths,
        "dataset switch keeps the user's path preference"
    );
    assert!(!groups.has_state());
    assert!(groups.arrivals.is_empty());

    let mut state = Inspector::default();
    assert!(state.groups.paths);
    state.groups.paths = false;
    state.groups.toggle(GroupKey::Host("clear.test".into()));
    state.reset();
    assert!(!state.groups.paths, "clear keeps the path preference");
    assert!(!state.groups.has_state());
}

#[test]
fn reveal_expands_all_real_id_ancestors_including_new_tunnel_buckets() {
    let rows = vec![
        get("get1", "reveal.test", "/a/b/c", 200, 300),
        failed("c1", "reveal.test", 443, 200),
        failed("c2", "reveal.test", 443, 100),
    ];
    let filters = Filters::default();
    let first = project_tree(rows.clone(), Tree::default(), &filters, "");
    let host_key = GroupKey::Host("reveal.test".into());
    let path_a = GroupKey::Path {
        host: "reveal.test".into(),
        prefix: "/a".into(),
    };
    let path_ab = GroupKey::Path {
        host: "reveal.test".into(),
        prefix: "/a/b".into(),
    };
    let tunnel_key = group_key(&first.rows, |key| matches!(key, GroupKey::Tunnel(_)));

    // Fold the host and both path ancestors; tunnel bucket is default folded.
    let mut groups = first.groups.clone();
    groups.toggle(host_key.clone());
    groups.toggle(path_a.clone());
    groups.toggle(path_ab.clone());
    let folded = project_tree(rows.clone(), groups, &filters, "");
    assert_eq!(folded.rows.len(), 1);
    assert_eq!(folded.rows[0].group_key(), Some(&host_key));

    // Revealing the real GET ID expands host and every path ancestor; the
    // unrelated default-folded tunnel bucket stays folded.
    let mut groups = folded.groups.clone();
    groups.request_reveal("get1".into());
    let revealed = project_tree(rows.clone(), groups, &filters, "");
    assert!(
        revealed
            .rows
            .iter()
            .any(|row| row.is_entity() && row.id == "get1")
    );
    assert!(
        revealed
            .rows
            .iter()
            .any(|row| row.group_key() == Some(&path_a))
    );
    assert!(
        revealed
            .rows
            .iter()
            .any(|row| row.group_key() == Some(&path_ab))
    );
    assert!(
        revealed
            .rows
            .iter()
            .all(|row| row.id != "c1" && row.id != "c2")
    );

    // Revealing a CONNECT member expands the host and the new tunnel bucket.
    let mut groups = revealed.groups.clone();
    groups.toggle(host_key.clone());
    groups.request_reveal("c1".into());
    let revealed = project_tree(rows.clone(), groups, &filters, "");
    assert!(
        revealed
            .rows
            .iter()
            .any(|row| row.is_entity() && row.id == "c1")
    );
    assert!(
        revealed
            .rows
            .iter()
            .any(|row| row.is_entity() && row.id == "c2")
    );
    assert!(!revealed.groups.is_folded(&tunnel_key));

    // A filtered-out or beyond-window ID cannot be revealed and does not panic.
    let mut groups = revealed.groups.clone();
    groups.request_reveal("get1".into());
    let filtered = project_tree(rows, groups, &filters, "no-such-match");
    assert!(filtered.rows.is_empty());

    // Ancestors come from the same typed constructors in top-down order.
    let connect_row = failed("c1", "reveal.test", 443, 200);
    let mut favorites = HashSet::new();
    favorites.insert("c1".into());
    let keys = Tree::default().ancestors(&connect_row, &favorites);
    assert_eq!(
        keys,
        vec![
            GroupKey::Host("reveal.test".into()),
            GroupKey::Tunnel(TunnelKey {
                host: "reveal.test".into(),
                port: 443,
                state: StatusKind::ConnectClientTlsFailed,
                source: TunnelSource::Local,
                device: None,
                app: None,
                favorite: true,
            }),
        ]
    );
    assert_eq!(
        Tree::default().parents(&connect_row),
        vec![
            GroupKey::Host("reveal.test".into()),
            GroupKey::Tunnel(TunnelKey {
                host: "reveal.test".into(),
                port: 443,
                state: StatusKind::ConnectClientTlsFailed,
                source: TunnelSource::Local,
                device: None,
                app: None,
                favorite: false,
            }),
        ]
    );
}

#[test]
fn typed_key_spaces_are_separate_and_fold_independently() {
    let rows = vec![
        get("path-leaf", "keys.test", "/a/b", 200, 300),
        failed("c1", "keys.test", 443, 200),
        failed("c2", "keys.test", 443, 100),
    ];
    let first = project_tree(rows.clone(), Tree::default(), &Filters::default(), "");
    let host_key = GroupKey::Host("keys.test".into());
    let path_key = GroupKey::Path {
        host: "keys.test".into(),
        prefix: "/a".into(),
    };
    let tunnel_key = group_key(&first.rows, |key| matches!(key, GroupKey::Tunnel(_)));
    assert_ne!(host_key, path_key);
    assert_ne!(host_key, tunnel_key);
    assert_ne!(path_key, tunnel_key);
    assert_ne!(host_key.id(), tunnel_key.id());

    // Folding the path group hides only the path leaf, not the tunnel bucket.
    let mut groups = first.groups.clone();
    groups.toggle(path_key.clone());
    let folded_path = project_tree(rows.clone(), groups, &Filters::default(), "");
    assert!(
        folded_path
            .rows
            .iter()
            .any(|row| row.group_key() == Some(&tunnel_key))
    );
    assert!(folded_path.rows.iter().all(|row| row.id != "path-leaf"));

    // Folding the tunnel bucket (re-folding from explicit expansion) hides
    // only its members; the path group is still expanded from its own key.
    let mut groups = expand(&folded_path, &tunnel_key);
    groups.toggle(path_key.clone());
    let expanded = project_tree(rows.clone(), groups, &Filters::default(), "");
    assert!(expanded.rows.iter().any(|row| row.id == "path-leaf"));
    assert!(expanded.rows.iter().any(|row| row.id == "c1"));
    let mut groups = expanded.groups.clone();
    groups.toggle(tunnel_key.clone());
    let folded_tunnel = project_tree(rows, groups, &Filters::default(), "");
    assert!(folded_tunnel.rows.iter().any(|row| row.id == "path-leaf"));
    assert!(
        folded_tunnel
            .rows
            .iter()
            .all(|row| row.id != "c1" && row.id != "c2")
    );

    // A real path whose text resembles a tunnel authority never shares its key.
    let same_name = vec![
        get("real", "keys.test", "/keys.test:443/x", 200, 20),
        failed("c1", "keys.test", 443, 10),
        failed("c2", "keys.test", 443, 5),
    ];
    let projection = project_tree(same_name, Tree::default(), &Filters::default(), "");
    let path_group = group_key(
        &projection.rows,
        |key| matches!(key, GroupKey::Path { prefix, .. } if prefix == "/keys.test:443"),
    );
    let tunnel_group = group_key(&projection.rows, |key| matches!(key, GroupKey::Tunnel(_)));
    assert_ne!(path_group, tunnel_group);
    assert_ne!(path_group.id(), tunnel_group.id());
}

#[test]
fn hot_and_cold_summaries_share_the_same_bucket_key_and_state() {
    use super::{TrafficListRecord, TrafficRecord, cold_summary, hot_summary};
    let mut record = proxy::mock::create_mock_traffic_records().remove(0);
    record.id = "hot-id".into();
    record.request.method = "CONNECT".into();
    record.request.uri = "https://example.com:443".into();
    record.request.host = Some("example.com".into());
    record.request.path = String::new();
    record.metadata.tls_enabled = true;
    record.metadata.inspection_mode = None;
    record.metadata.source = proxy::TrafficSource::Proxy;
    record.metadata.connection_id = Some("hot-id".into());
    record.metadata.device_id = None;
    record.metadata.device_name = None;
    record.metadata.source_app = None;
    record.metadata.tags.clear();
    record.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
        failure: Some(proxy::timing::Failure::ClientTls),
        ..Default::default()
    }));
    if let Some(response) = record.response.as_mut() {
        response.status_code = 525;
        response.headers.clear();
    }
    let mut cold = record.clone();
    cold.id = "cold-id".into();
    let hot_row = hot_summary(&TrafficRecord::Proxy(Box::new(record)), false).expect("hot row");
    let cold_row = cold_summary(&TrafficListRecord::from_record(&TrafficRecord::Proxy(
        Box::new(cold),
    )));
    assert_eq!(
        classify_tunnel(&hot_row),
        Some(StatusKind::ConnectClientTlsFailed)
    );
    assert_eq!(
        classify_tunnel(&cold_row),
        Some(StatusKind::ConnectClientTlsFailed)
    );
    let favorites = HashSet::new();
    assert_eq!(
        tunnel_key(&hot_row, &favorites),
        tunnel_key(&cold_row, &favorites)
    );
    let projection = project_tree(
        vec![hot_row, cold_row],
        Tree::default(),
        &Filters::default(),
        "",
    );
    let bucket = projection
        .rows
        .iter()
        .find(|row| tunnel_key_of(row).is_some())
        .expect("shared bucket");
    assert_eq!(bucket.count, 2);
    assert_eq!(
        bucket
            .bucket
            .as_ref()
            .and_then(|info| info.status)
            .map(|status| status.kind),
        Some(StatusKind::ConnectClientTlsFailed)
    );
}

#[test]
fn selection_never_targets_group_headers_and_hidden_selection_keeps_detail() {
    // A group header ID that collides with a real session ID cannot stand in
    // for the selected session.
    let mut state = Inspector::default();
    let entity = Row {
        id: "group-x.test".into(),
        record_type: "Proxy".into(),
        start_time: 1,
        ..Default::default()
    };
    let group = Row {
        id: "group-x.test".into(),
        record_type: "Group".into(),
        group: Some(GroupKey::Host("x.test".into())),
        ..Default::default()
    };
    state.rows = vec![group, entity];
    let request = state.begin_detail("group-x.test".into());
    assert_eq!(state.selected_ix, Some(1));
    assert!(state.accepts_detail("group-x.test", request));
    assert!(state.rows[0].is_group() && !state.rows[0].is_entity());
    assert!(state.rows[1].is_entity());

    // Folding the selected session's ancestors clears the visible index but
    // preserves the selected ID, pending detail request and list state.
    let mut state = Inspector::default();
    let rows = vec![get("selected", "hidden.test", "/a/b", 200, 10)];
    let first = project_tree(rows.clone(), Tree::default(), &Filters::default(), "");
    state.apply_rows(state.revision, first, None);
    let request = state.begin_detail("selected".into());
    assert!(state.selected_ix.is_some());
    let mut groups = state.groups.clone();
    groups.toggle(GroupKey::Host("hidden.test".into()));
    let folded = project_tree(rows, groups, &Filters::default(), "");
    state.apply_rows(state.revision, folded, None);
    assert_eq!(state.selected, "selected");
    assert!(state.selected_ix.is_none());
    assert!(state.accepts_detail("selected", request));
}

#[test]
fn bucket_key_is_stable_across_members_and_tree_toggle_keeps_state() {
    let first_rows = vec![
        failed("a1", "stable.test", 443, 200),
        failed("a2", "stable.test", 443, 100),
    ];
    let first = project_tree(first_rows.clone(), Tree::default(), &Filters::default(), "");
    let key = group_key(&first.rows, |key| matches!(key, GroupKey::Tunnel(_)));
    let expanded = project_tree(
        first_rows.clone(),
        expand(&first, &key),
        &Filters::default(),
        "",
    );
    assert!(!expanded.groups.is_folded(&key));

    // Different first member ID, count, and time range keep the same key.
    let other_rows = vec![
        failed("z9", "stable.test", 443, 900),
        failed("z8", "stable.test", 443, 800),
        failed("z7", "stable.test", 443, 700),
    ];
    let other = project_tree(other_rows, Tree::default(), &Filters::default(), "");
    let other_key = group_key(&other.rows, |key| matches!(key, GroupKey::Tunnel(_)));
    assert_eq!(key, other_key);
    assert_eq!(key.id(), other_key.id());
    assert!(!key.id().contains("a1"));
    assert!(!key.id().contains("200"));
    assert!(!key.id().contains(":2:"));

    // Aggregation off is the per-row timeline; folding state survives and the
    // real rows are untouched.
    let list = project(
        first_rows.clone(),
        false,
        String::new(),
        false,
        expanded.groups.clone(),
        &Filters::default(),
        None,
    );
    assert!(list.rows.iter().all(|row| row.is_entity()));
    assert_eq!(entity_ids(&list.rows), vec!["a1", "a2"]);
    assert!(list.groups.expanded.contains(&key));
    let back = project_tree(first_rows, list.groups, &Filters::default(), "");
    assert!(back.rows.iter().any(|row| row.id == "a1"));
    assert!(!back.groups.is_folded(&key));
}

#[test]
fn duplicate_ids_count_once_but_real_rows_are_preserved() {
    let rows = vec![
        failed("same", "dup.test", 443, 30),
        failed("same", "dup.test", 443, 20),
        failed("other", "dup.test", 443, 10),
    ];
    let projection = project_tree(rows.clone(), Tree::default(), &Filters::default(), "");
    let key = group_key(&projection.rows, |key| matches!(key, GroupKey::Tunnel(_)));
    let bucket = projection
        .rows
        .iter()
        .find(|row| row.group_key() == Some(&key))
        .expect("bucket");
    assert_eq!(bucket.count, 2, "xN counts distinct IDs in the window");
    let expanded = project_tree(rows, expand(&projection, &key), &Filters::default(), "");
    let members = expanded
        .rows
        .iter()
        .filter(|row| row.is_entity())
        .collect::<Vec<_>>();
    assert_eq!(members.len(), 3, "expanded view preserves real rows");
    assert_eq!(members[0].depth, 2);
}

#[test]
fn favorites_only_filter_runs_before_bucketing() {
    let rows = vec![
        failed("f1", "filter.test", 443, 20),
        failed("f2", "filter.test", 443, 10),
    ];
    let mut filters = filters_with_favorites(&["f1"]);
    filters.favorites_only = true;
    let list = project(
        rows.clone(),
        false,
        String::new(),
        false,
        Tree::default(),
        &filters,
        None,
    );
    let tree = project_tree(rows, Tree::default(), &filters, "");
    assert_eq!(list.matched, 1);
    assert_eq!(tree.matched, 1);
    assert_eq!(entity_ids(&list.rows), vec!["f1"]);
    assert_eq!(entity_ids(&tree.rows), vec!["f1"]);
    assert!(tree.rows.iter().all(|row| tunnel_key_of(row).is_none()));
}
