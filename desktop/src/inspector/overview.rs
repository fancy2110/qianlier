//! Structured Overview tab model and rendering. `build_overview` is a pure
//! projection of a proxy record so grouping, localization and empty-value
//! omission stay deterministic and unit-testable without a window.
use super::status::kind_description;
use super::*;
use gpui_kit::component::{
    alert::Alert, clipboard::Clipboard, collapsible::Collapsible,
    description_list::DescriptionList, hover_card::HoverCard, tag::Tag,
};
#[cfg(test)]
use gpui_kit::test::TestSupportExt;
use proxy::{InspectionMode, TrafficRecord, TrafficSource, TunnelType};
use qianlier::model::measurement::Measurement;
use qianlier::model::status::{
    ConnectionStage, StatusClass, StatusEvidence, StatusTone, classify_status,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Overview {
    pub(super) alert: Option<OverviewAlert>,
    pub(super) sections: Vec<Section>,
    pub(super) raw_json: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AlertTone {
    Danger,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct OverviewAlert {
    pub(super) tone: AlertTone,
    pub(super) title: String,
    pub(super) detail: String,
    pub(super) tab: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Section {
    pub(super) id: &'static str,
    pub(super) title: String,
    pub(super) fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Field {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) value: Value,
    /// Span the full grid width (tags and multi-line notes).
    pub(super) full: bool,
    /// Optional edit tab for tags (6) and notes (7).
    pub(super) edit_tab: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CopyDetailsSource {
    LocalClientTls,
    UnverifiedResponseHeader { header: &'static str },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Value {
    Status {
        class: StatusClass,
        description: String,
    },
    Text(String),
    Mono(String),
    Copy {
        text: String,
        display: String,
        mono: bool,
        hover: bool,
        details_source: Option<CopyDetailsSource>,
    },
    Jump {
        text: String,
        tab: usize,
    },
    Tags(Vec<String>),
    Replay {
        id: String,
        display: String,
    },
    Missing,
}

fn copy_details_title(source: CopyDetailsSource, locale: Locale) -> &'static str {
    match source {
        CopyDetailsSource::LocalClientTls => {
            locale.text("Local client TLS error", "本地客户端 TLS 错误")
        }
        CopyDetailsSource::UnverifiedResponseHeader { .. } => {
            locale.text("Unverified response header", "未经本地验证的响应头原文")
        }
    }
}

fn copy_details_header(source: CopyDetailsSource) -> &'static str {
    match source {
        CopyDetailsSource::LocalClientTls => "X-Qianlier-Tls-Error",
        CopyDetailsSource::UnverifiedResponseHeader { header } => header,
    }
}

fn field(id: &str, label: impl Into<String>, value: Value) -> Field {
    Field {
        id: id.to_owned(),
        label: label.into(),
        value,
        full: false,
        edit_tab: None,
    }
}

fn nonempty(value: &Option<String>) -> Option<&str> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(super) fn inspection_label(mode: InspectionMode, locale: Locale) -> &'static str {
    match mode {
        InspectionMode::Http => locale.text("Plain HTTP inspection", "HTTP 明文解析"),
        InspectionMode::HttpsMitm => locale.text("HTTPS decryption", "HTTPS 解密"),
        InspectionMode::TlsPassthrough => {
            locale.text("TLS pass-through (not decrypted)", "TLS 透传（未解密）")
        }
        InspectionMode::RawTcp => locale.text("Raw TCP", "原始 TCP"),
        InspectionMode::UdpUnsupported => locale.text("UDP unsupported", "UDP 不支持"),
    }
}

pub(super) fn source_label(source: TrafficSource, locale: Locale) -> &'static str {
    match source {
        TrafficSource::Proxy => locale.text("Proxy", "代理"),
        TrafficSource::Capture => locale.text("Capture", "抓包"),
        TrafficSource::Tunnel => locale.text("Tunnel", "隧道"),
    }
}

pub(super) fn tunnel_label(tunnel: TunnelType, locale: Locale) -> &'static str {
    match tunnel {
        TunnelType::LanDirect => locale.text("LAN direct", "局域网直连"),
        TunnelType::ExistingVpn => locale.text("Existing VPN", "现有 VPN"),
        TunnelType::ReverseTunnel => locale.text("Reverse tunnel", "反向隧道"),
        TunnelType::UsbBridge => locale.text("USB bridge", "USB 桥接"),
    }
}

/// Truncate a long identifier in the middle, keeping its start and end.
pub(super) fn truncate_middle(value: &str, max: usize) -> String {
    let count = value.chars().count();
    if count <= max {
        return value.to_owned();
    }
    let head = max.saturating_sub(1) / 2;
    let tail = max.saturating_sub(1) - head;
    let start: String = value.chars().take(head).collect();
    let end: String = value.chars().skip(count - tail).collect();
    format!("{start}…{end}")
}

/// Case-insensitive joined response header value.
pub(super) fn response_header(record: &TrafficRecord, name: &str) -> Option<String> {
    let values = record
        .response
        .as_ref()?
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))?
        .1;
    let joined = values
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    (!joined.is_empty()).then_some(joined)
}

fn request_size(record: &TrafficRecord) -> Option<u64> {
    record
        .request
        .content_length
        .or_else(|| record.request.body.as_ref().map(|body| body.size as u64))
}

fn app_label(app: &proxy::SourceApp) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(name) = nonempty(&app.name) {
        parts.push(name.to_owned());
    }
    if let Some(bundle) = nonempty(&app.bundle_id) {
        parts.push(bundle.to_owned());
    } else if let Some(pid) = app.pid {
        parts.push(format!("pid:{pid}"));
    }
    if parts.is_empty() {
        nonempty(&app.path).map(str::to_owned)
    } else {
        Some(parts.join(" · "))
    }
}

fn device_label(record: &TrafficRecord) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(name) = nonempty(&record.metadata.device_name) {
        parts.push(name.to_owned());
    }
    if let Some(id) = nonempty(&record.metadata.device_id) {
        parts.push(id.to_owned());
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn status_value(record: &TrafficRecord, locale: Locale) -> Value {
    let measurement = Measurement::from_record(record);
    let class = classify_status(StatusEvidence {
        stage: ConnectionStage::from_proxy(record),
        status_code: record
            .response
            .as_ref()
            .map(|response| response.status_code),
        transfer_failed: measurement.failure,
        pending: measurement.pending,
    });
    Value::Status {
        class,
        description: kind_description(class.kind, locale).to_owned(),
    }
}

fn summary_section(record: &TrafficRecord, locale: Locale) -> Section {
    let mut fields = vec![field(
        "status",
        locale.text("Result", "结果"),
        status_value(record, locale),
    )];
    if let Some(ms) = record.timing.total_duration_ms {
        fields.push(field(
            "duration",
            locale.text("Duration", "耗时"),
            Value::Jump {
                text: format!("{ms} ms"),
                tab: 3,
            },
        ));
    }
    if let Some(size) = record
        .response
        .as_ref()
        .and_then(|response| response.transferred_body_size(&record.request.method))
    {
        fields.push(field(
            "response_size",
            locale.text("Response size", "响应大小"),
            Value::Mono(super::list::format_size(size)),
        ));
    }
    if let Some(size) = request_size(record) {
        fields.push(field(
            "request_size",
            locale.text("Request size", "请求大小"),
            Value::Mono(super::list::format_size(size)),
        ));
    }
    let version = record.metadata.http_version.trim();
    let secure = if record.metadata.tls_enabled {
        locale.text("TLS", "TLS")
    } else {
        locale.text("Plaintext", "明文")
    };
    let protocol = if version.is_empty() {
        secure.to_owned()
    } else {
        format!("{version} · {secure}")
    };
    fields.push(field(
        "protocol",
        locale.text("Protocol", "协议"),
        Value::Text(protocol),
    ));
    if let Some(mode) = record.metadata.inspection_mode {
        fields.push(field(
            "disposition",
            locale.text("Disposition", "处置"),
            Value::Text(inspection_label(mode, locale).to_owned()),
        ));
    }
    Section {
        id: "summary",
        title: locale.text("Summary", "摘要").to_owned(),
        fields,
    }
}

fn connection_section(record: &TrafficRecord, locale: Locale) -> Section {
    let mut fields = vec![field(
        "source",
        locale.text("Source", "来源"),
        Value::Text(source_label(record.metadata.source, locale).to_owned()),
    )];
    for (id, label, value) in [
        (
            "client_addr",
            locale.text("Client address", "客户端地址"),
            &record.metadata.client_addr,
        ),
        (
            "server_addr",
            locale.text("Server address", "服务端地址"),
            &record.metadata.server_addr,
        ),
    ] {
        let value = value.trim();
        if !value.is_empty() {
            fields.push(field(
                id,
                label,
                Value::Copy {
                    text: value.to_owned(),
                    display: value.to_owned(),
                    mono: true,
                    hover: false,
                    details_source: None,
                },
            ));
        }
    }
    let encryption = if record.metadata.tls_enabled {
        let mut parts = Vec::new();
        match nonempty(&record.metadata.tls_version) {
            Some(version) => parts.push(version.to_owned()),
            None => parts.push("TLS".to_owned()),
        }
        if let Some(cipher) = nonempty(&record.metadata.cipher_suite) {
            parts.push(cipher.to_owned());
        }
        parts.join(" · ")
    } else {
        locale.text("Plaintext", "明文").to_owned()
    };
    fields.push(field(
        "encryption",
        locale.text("Encryption", "加密"),
        Value::Text(encryption),
    ));
    if let Some(id) = nonempty(&record.metadata.connection_id) {
        fields.push(field(
            "connection_id",
            locale.text("Connection ID", "连接 ID"),
            Value::Copy {
                text: id.to_owned(),
                display: truncate_middle(id, 20),
                mono: true,
                hover: true,
                details_source: None,
            },
        ));
    }
    Section {
        id: "connection",
        title: locale.text("Connection", "连接").to_owned(),
        fields,
    }
}

fn device_section(record: &TrafficRecord, locale: Locale) -> Option<Section> {
    let has_device = nonempty(&record.metadata.device_id).is_some()
        || nonempty(&record.metadata.device_name).is_some();
    if !has_device && record.metadata.source_app.is_none() && record.metadata.tunnel_type.is_none()
    {
        return None;
    }
    let mut fields = Vec::new();
    if let Some(device) = device_label(record) {
        fields.push(field(
            "device",
            locale.text("Device", "设备"),
            Value::Text(device),
        ));
    }
    if let Some(app) = record.metadata.source_app.as_ref().and_then(app_label) {
        fields.push(field(
            "app",
            locale.text("Application", "应用"),
            Value::Text(app),
        ));
    }
    if let Some(tunnel) = record.metadata.tunnel_type {
        fields.push(field(
            "tunnel_type",
            locale.text("Tunnel mode", "隧道模式"),
            Value::Text(tunnel_label(tunnel, locale).to_owned()),
        ));
    }
    (!fields.is_empty()).then(|| Section {
        id: "device",
        title: locale.text("Device & app", "设备与应用").to_owned(),
        fields,
    })
}

fn tags_section(record: &TrafficRecord, locale: Locale) -> Option<Section> {
    let notes = nonempty(&record.metadata.notes);
    let replay_of = nonempty(&record.metadata.replay_of);
    if record.metadata.tags.is_empty() && notes.is_none() && replay_of.is_none() {
        return None;
    }
    let mut fields = Vec::new();
    let mut tags = field(
        "tags",
        locale.text("Tags", "标签"),
        Value::Tags(record.metadata.tags.clone()),
    );
    tags.full = true;
    tags.edit_tab = Some(6);
    fields.push(tags);
    if let Some(notes) = notes {
        let mut note = field(
            "notes",
            locale.text("Notes", "备注"),
            Value::Text(notes.to_owned()),
        );
        note.full = true;
        note.edit_tab = Some(7);
        fields.push(note);
    }
    if let Some(id) = replay_of {
        fields.push(field(
            "replay_of",
            locale.text("Replayed from", "重放自"),
            Value::Replay {
                id: id.to_owned(),
                display: truncate_middle(id, 20),
            },
        ));
    }
    Some(Section {
        id: "tags",
        title: locale.text("Tags & notes", "标记与备注").to_owned(),
        fields,
    })
}

fn alert(record: &TrafficRecord, locale: Locale) -> Option<OverviewAlert> {
    let stage = ConnectionStage::from_proxy(record);
    // Response headers can come from an ordinary server or an imported HAR.
    // Only the shared classifier's native CONNECT evidence can attribute a
    // local TLS or upstream dial failure.
    let (danger, tab) = match stage {
        ConnectionStage::ConnectClientTlsFailed => (true, 8),
        ConnectionStage::ConnectDialFailed => (false, 3),
        _ => return None,
    };
    let (failure_stage, tls_reason, tls_error, tunnel_error) = match stage {
        ConnectionStage::ConnectClientTlsFailed => (
            locale.text("client TLS", "客户端 TLS"),
            response_header(record, "X-Qianlier-Tls-Reason"),
            response_header(record, "X-Qianlier-Tls-Error"),
            None,
        ),
        ConnectionStage::ConnectDialFailed => (
            locale.text("upstream connect", "上游连接"),
            None,
            None,
            response_header(record, "X-Qianlier-Tunnel-Error"),
        ),
        _ => return None,
    };
    let title = if danger {
        locale.text("TLS handshake failed", "TLS 握手失败")
    } else {
        locale.text("Upstream connection failed", "上游连接失败")
    };
    let mut parts = Vec::new();
    parts.push(format!("{}: {failure_stage}", locale.text("Stage", "阶段")));
    if let Some(value) = tls_reason {
        parts.push(format!("{}: {value}", locale.text("Reason", "原因")));
    }
    if let Some(value) = tls_error {
        parts.push(format!(
            "{}: {}",
            locale.text("Error", "错误"),
            truncate_middle(&value, 120)
        ));
    }
    if let Some(value) = tunnel_error {
        parts.push(format!("{}: {value}", locale.text("Tunnel", "隧道")));
    }
    let detail = if parts.is_empty() {
        let status = status_value(record, locale);
        match status {
            Value::Status { description, .. } if !description.is_empty() => description,
            _ => locale.text("Tunnel failed", "隧道失败").to_owned(),
        }
    } else {
        parts.join(" · ")
    };
    Some(OverviewAlert {
        tone: if danger {
            AlertTone::Danger
        } else {
            AlertTone::Warning
        },
        title: title.to_owned(),
        detail,
        tab,
    })
}

fn alert_action_label(tab: usize, locale: Locale, narrow: bool) -> (&'static str, &'static str) {
    let full = if tab == 8 {
        locale.text("View SSL details", "查看 SSL 详情")
    } else {
        locale.text("View timing details", "查看耗时详情")
    };
    let short = if tab == 8 {
        locale.text("SSL", "SSL")
    } else {
        locale.text("Timing", "耗时")
    };
    (if narrow { short } else { full }, full)
}

pub(super) fn build_overview(record: &TrafficRecord, locale: Locale) -> Overview {
    let mut sections = vec![
        summary_section(record, locale),
        connection_section(record, locale),
    ];
    if let Some(section) = device_section(record, locale) {
        sections.push(section);
    }
    if let Some(section) = tags_section(record, locale) {
        sections.push(section);
    }
    Overview {
        alert: alert(record, locale),
        sections,
        raw_json: serde_json::to_string_pretty(&record.metadata).unwrap_or_else(|e| e.to_string()),
    }
}

fn render_value(
    prefix: &'static str,
    section: &'static str,
    field: &Field,
    locale: Locale,
    details_focus: Option<&FocusHandle>,
    cx: &mut Cx,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let mono = cx.theme().mono_font_family.clone();
    let value = match &field.value {
        Value::Status { class, description } => {
            let tag = match class.tone {
                StatusTone::Neutral => Tag::secondary(),
                StatusTone::Success => Tag::success(),
                StatusTone::Info => Tag::info(),
                StatusTone::Warning => Tag::warning(),
                StatusTone::Danger => Tag::danger(),
            }
            .rounded_full()
            .child(SharedString::from(
                class
                    .code
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "—".into()),
            ));
            h_flex()
                .min_w_0()
                .gap_2()
                .items_center()
                .flex_wrap()
                .child(tag)
                .child(div().min_w_0().text_color(muted).child(description.clone()))
                .into_any_element()
        }
        Value::Text(text) => div()
            .min_w_0()
            .whitespace_normal()
            .child(text.clone())
            .into_any_element(),
        Value::Mono(text) => div()
            .min_w_0()
            .font_family(mono)
            .child(text.clone())
            .into_any_element(),
        Value::Copy {
            text,
            display,
            mono: is_mono,
            hover,
            details_source,
        } => {
            let display_el = div()
                .min_w_0()
                .truncate()
                .when(*is_mono, |d| d.font_family(mono.clone()))
                .child(display.clone());
            let display_el = if *hover {
                let full = text.clone();
                let font = mono.clone();
                HoverCard::new(SharedString::from(format!(
                    "{prefix}-hover-{section}-{}",
                    field.id
                )))
                .trigger(display_el)
                .content(move |_, _, _| {
                    div()
                        .max_w(rems(24.))
                        .font_family(font.clone())
                        .child(full.clone())
                        .into_any_element()
                })
                .into_any_element()
            } else {
                display_el.into_any_element()
            };
            let display_el = div()
                .id(SharedString::from(format!(
                    "{prefix}-preview-{section}-{}",
                    field.id
                )))
                .flex_1()
                .min_w_0()
                .child(display_el);
            #[cfg(test)]
            let display_el = display_el.test_support();
            let copy_subject = match details_source {
                Some(source) => copy_details_header(*source),
                None => field.label.as_str(),
            };
            let copy_label = format!("{} · {copy_subject} · {text}", locale.text("Copy", "复制"));
            let copy = div().flex_shrink_0().child(
                Clipboard::new(SharedString::from(format!(
                    "{prefix}-copy-{section}-{}",
                    field.id
                )))
                .value(text.clone())
                .tooltip(copy_label.clone())
                .accessibility_label(copy_label)
                .xsmall(),
            );
            let mut actions = h_flex().flex_shrink_0().gap_1().items_center().child(copy);
            if let Some(source) = details_source {
                let title = copy_details_title(*source, locale);
                let full = text.clone();
                let trigger_focus = details_focus.cloned();
                actions = actions.child(
                    Button::new(SharedString::from(format!(
                        "{prefix}-details-{section}-{}",
                        field.id
                    )))
                    .ghost()
                    .xsmall()
                    .flex_shrink_0()
                    .when_some(details_focus, |button, focus| button.track_focus(focus))
                    .icon(ui::icon(ui::Glyph::ScanSearch).size_3())
                    .tooltip(title)
                    .accessibility_label(format!(
                        "{} · {title} · {copy_subject}",
                        locale.text("Details", "详情")
                    ))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some(focus) = &trigger_focus {
                            w.focus(focus, cx);
                        }
                        s.inspect_text(title, full.clone(), w, cx);
                    })),
                );
            }
            h_flex()
                .min_w_0()
                .gap_1()
                .items_center()
                .child(display_el)
                .child(actions)
                .into_any_element()
        }
        Value::Jump { text, tab } => {
            let hint = match *tab {
                3 => locale.text("View timing details", "查看耗时详情"),
                6 => locale.text("Edit tags", "编辑标签"),
                7 => locale.text("Edit notes", "编辑备注"),
                _ => locale.text("Open tab", "打开标签页"),
            };
            let target = *tab;
            Button::new(SharedString::from(format!(
                "{prefix}-jump-{section}-{}",
                field.id
            )))
            .ghost()
            .xsmall()
            .font_family(mono)
            .label(text.clone())
            .tooltip(hint)
            .accessibility_label(format!("{text} · {hint}"))
            .on_click(cx.listener(move |s, _, w, cx| s.select_detail_tab(target, w, cx)))
            .into_any_element()
        }
        Value::Tags(tags) => {
            if tags.is_empty() {
                div().text_color(muted).child("—").into_any_element()
            } else {
                h_flex()
                    .min_w_0()
                    .gap_1()
                    .flex_wrap()
                    .children(tags.iter().map(|tag| {
                        Tag::secondary()
                            .small()
                            .child(tag.clone())
                            .into_any_element()
                    }))
                    .into_any_element()
            }
        }
        Value::Replay { id, display } => {
            let target = id.clone();
            let hint = format!(
                "{} · {id}",
                locale.text("Open original session", "打开原会话")
            );
            Button::new(SharedString::from(format!(
                "{prefix}-replay-{section}-{}",
                field.id
            )))
            .ghost()
            .xsmall()
            .font_family(mono)
            .label(display.clone())
            .tooltip(hint.clone())
            .accessibility_label(hint)
            .on_click(cx.listener(move |s, _, w, cx| s.open_replay_original(target.clone(), w, cx)))
            .into_any_element()
        }
        Value::Missing => div().text_color(muted).child("—").into_any_element(),
    };
    let mut row = h_flex()
        .id(SharedString::from(format!(
            "{prefix}-field-{section}-{}",
            field.id
        )))
        .min_w_0()
        .gap_1()
        .items_center()
        .child(value);
    if let Some(tab) = field.edit_tab {
        let hint = match tab {
            6 => locale.text("Edit tags", "编辑标签"),
            7 => locale.text("Edit notes", "编辑备注"),
            _ => locale.text("Edit", "编辑"),
        };
        row = row.child(
            Button::new(SharedString::from(format!(
                "{prefix}-edit-{section}-{}",
                field.id
            )))
            .ghost()
            .xsmall()
            .icon(ui::icon(ui::Glyph::Pencil).size_3())
            .tooltip(hint)
            .accessibility_label(hint)
            .on_click(cx.listener(move |s, _, w, cx| s.select_detail_tab(tab, w, cx))),
        );
    }
    #[cfg(test)]
    let row = row.test_support();
    row.into_any_element()
}

fn render_section(
    section: &Section,
    prefix: &'static str,
    narrow: bool,
    locale: Locale,
    details_focus: Option<&FocusHandle>,
    cx: &mut Cx,
) -> AnyElement {
    let columns = if narrow { 1 } else { 2 };
    let mut list = DescriptionList::horizontal()
        .small()
        .bordered(true)
        .columns(columns)
        .label_width(if narrow { rems(8.) } else { rems(10.) });
    for field in &section.fields {
        let span = if field.full { columns } else { 1 };
        list = list.item(
            SharedString::from(field.label.clone()),
            render_value(prefix, section.id, field, locale, details_focus, cx),
            span,
        );
    }
    let title = div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().muted_foreground)
        .child(section.title.clone());
    let card = v_flex()
        .id(SharedString::from(format!(
            "{prefix}-section-{}",
            section.id
        )))
        .gap_1()
        .min_w_0()
        .child(title)
        .child(list);
    #[cfg(test)]
    let card = card.test_support();
    card.into_any_element()
}

pub(super) fn render_sections(
    sections: &[Section],
    prefix: &'static str,
    narrow: bool,
    locale: Locale,
    details_focus: Option<&FocusHandle>,
    cx: &mut Cx,
) -> AnyElement {
    v_flex()
        .min_w_0()
        .gap_3()
        .children(
            sections
                .iter()
                .map(|section| render_section(section, prefix, narrow, locale, details_focus, cx)),
        )
        .into_any_element()
}

impl Workspace {
    pub(super) fn overview_view(&self, width: Pixels, w: &Window, cx: &mut Cx) -> AnyElement {
        let locale = self.locale();
        let narrow = width < w.rem_size() * 43.;
        let model = self
            .ins
            .overview
            .clone()
            .or_else(|| {
                self.ins
                    .record
                    .as_deref()
                    .and_then(qianlier::model::traffic::TrafficRecord::as_proxy)
                    .map(|record| build_overview(record, locale))
            })
            .unwrap_or_else(|| Overview {
                alert: None,
                sections: vec![],
                raw_json: String::new(),
            });
        let mut body = v_flex().min_w_0().gap_3();
        if let Some(alert) = &model.alert {
            let variant = match alert.tone {
                AlertTone::Danger => Alert::error("overview-alert", alert.detail.clone()),
                AlertTone::Warning => Alert::warning("overview-alert", alert.detail.clone()),
            }
            .title(alert.title.clone());
            let jump_tab = alert.tab;
            let (view_details, full_view_details) = alert_action_label(jump_tab, locale, narrow);
            let block = v_flex()
                .id("overview-alert-block")
                .min_w_0()
                .gap_1()
                .child(variant)
                .child(
                    Button::new("overview-view-failure-details")
                        .small()
                        .ghost()
                        .icon(
                            ui::icon(if jump_tab == 8 {
                                ui::Glyph::ShieldAlert
                            } else {
                                ui::Glyph::Clock
                            })
                            .size_3(),
                        )
                        .label(view_details)
                        .tooltip(full_view_details)
                        .accessibility_label(full_view_details)
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.select_detail_tab(jump_tab, w, cx)),
                        ),
                );
            #[cfg(test)]
            let block = block.test_support();
            body = body.child(block);
        }
        body = body.child(render_sections(
            &model.sections,
            "overview",
            narrow,
            locale,
            None,
            cx,
        ));
        let raw_label = locale.text("Raw metadata (JSON)", "原始元数据（JSON）");
        let open = self.ins.overview_raw_open;
        let toggle = Button::new("overview-raw-toggle")
            .ghost()
            .xsmall()
            .icon(ui::icon(if open {
                ui::Glyph::ChevronDown
            } else {
                ui::Glyph::ChevronRight
            }))
            .label(raw_label)
            .aria_expanded(open)
            .toggled(open)
            .tooltip(raw_label)
            .on_click(cx.listener(|s, _, _, cx| {
                s.ins.overview_raw_open = !s.ins.overview_raw_open;
                cx.notify();
            }));
        let lines = model
            .raw_json
            .lines()
            .map(|line| {
                div()
                    .whitespace_nowrap()
                    .child(SharedString::from(line.to_owned()))
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let raw = div()
            .id("overview-raw-json")
            .min_w_0()
            .overflow_x_scroll()
            .p_2()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().sidebar)
            .text_xs()
            .font_family(cx.theme().mono_font_family.clone())
            .children(lines);
        #[cfg(test)]
        let raw = raw.test_support();
        let raw_block = v_flex()
            .id("overview-raw")
            .min_w_0()
            .gap_1()
            .child(toggle)
            .child(
                Collapsible::new()
                    .open(open)
                    .content(raw)
                    .into_any_element(),
            );
        #[cfg(test)]
        let raw_block = raw_block.test_support();
        body = body.child(raw_block);
        let scroller = div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scrollbar()
            .p_3()
            .child(body);
        let scroll = div()
            .id("overview-scroll")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(scroller);
        #[cfg(test)]
        let scroll = scroll.test_support();
        scroll.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AlertTone, CopyDetailsSource, Field, Overview, Section, Value, alert_action_label,
        build_overview, copy_details_title, inspection_label, source_label, tunnel_label,
    };
    use crate::Locale;
    use proxy::{InspectionMode, TrafficRecord, TrafficSource, TunnelType};

    #[test]
    fn detail_titles_follow_typed_header_provenance() {
        assert_eq!(
            copy_details_title(CopyDetailsSource::LocalClientTls, Locale::En),
            "Local client TLS error"
        );
        assert_eq!(
            copy_details_title(
                CopyDetailsSource::UnverifiedResponseHeader {
                    header: "X-Qianlier-Tls-Error",
                },
                Locale::ZhCn
            ),
            "未经本地验证的响应头原文"
        );
    }

    #[test]
    fn alert_actions_keep_a_short_visible_label_in_narrow_details() {
        assert_eq!(
            alert_action_label(8, Locale::En, true),
            ("SSL", "View SSL details")
        );
        assert_eq!(
            alert_action_label(3, Locale::ZhCn, true),
            ("耗时", "查看耗时详情")
        );
        assert_eq!(
            alert_action_label(8, Locale::En, false),
            ("View SSL details", "View SSL details")
        );
    }
    use qianlier::model::status::{StatusKind, StatusTone};

    fn fixture(key: &str) -> TrafficRecord {
        let scenario = proxy::fixtures::scenario(key).expect("scenario");
        proxy::mock::scenario_to_record(&scenario, 0)
    }

    fn section<'a>(overview: &'a Overview, id: &str) -> &'a Section {
        overview
            .sections
            .iter()
            .find(|section| section.id == id)
            .unwrap_or_else(|| panic!("missing section {id}"))
    }

    fn field<'a>(section: &'a Section, id: &str) -> &'a Field {
        section
            .fields
            .iter()
            .find(|field| field.id == id)
            .unwrap_or_else(|| panic!("missing field {id} in {}", section.id))
    }

    fn has_field(overview: &Overview, section_id: &str, field_id: &str) -> bool {
        overview
            .sections
            .iter()
            .filter(|section| section.id == section_id)
            .flat_map(|section| section.fields.iter())
            .any(|field| field.id == field_id)
    }

    #[test]
    fn enums_are_localized_in_both_languages() {
        assert_eq!(
            inspection_label(InspectionMode::Http, Locale::ZhCn),
            "HTTP 明文解析"
        );
        assert_eq!(
            inspection_label(InspectionMode::HttpsMitm, Locale::ZhCn),
            "HTTPS 解密"
        );
        assert_eq!(
            inspection_label(InspectionMode::TlsPassthrough, Locale::ZhCn),
            "TLS 透传（未解密）"
        );
        assert_eq!(
            inspection_label(InspectionMode::RawTcp, Locale::ZhCn),
            "原始 TCP"
        );
        assert_eq!(
            inspection_label(InspectionMode::UdpUnsupported, Locale::ZhCn),
            "UDP 不支持"
        );
        assert_eq!(
            inspection_label(InspectionMode::Http, Locale::En),
            "Plain HTTP inspection"
        );
        assert_eq!(
            inspection_label(InspectionMode::HttpsMitm, Locale::En),
            "HTTPS decryption"
        );
        assert_eq!(
            inspection_label(InspectionMode::TlsPassthrough, Locale::En),
            "TLS pass-through (not decrypted)"
        );
        assert_eq!(
            inspection_label(InspectionMode::RawTcp, Locale::En),
            "Raw TCP"
        );
        assert_eq!(
            inspection_label(InspectionMode::UdpUnsupported, Locale::En),
            "UDP unsupported"
        );

        assert_eq!(source_label(TrafficSource::Proxy, Locale::ZhCn), "代理");
        assert_eq!(source_label(TrafficSource::Capture, Locale::ZhCn), "抓包");
        assert_eq!(source_label(TrafficSource::Tunnel, Locale::ZhCn), "隧道");
        assert_eq!(source_label(TrafficSource::Proxy, Locale::En), "Proxy");
        assert_eq!(source_label(TrafficSource::Capture, Locale::En), "Capture");
        assert_eq!(source_label(TrafficSource::Tunnel, Locale::En), "Tunnel");

        assert_eq!(
            tunnel_label(TunnelType::LanDirect, Locale::ZhCn),
            "局域网直连"
        );
        assert_eq!(
            tunnel_label(TunnelType::ExistingVpn, Locale::ZhCn),
            "现有 VPN"
        );
        assert_eq!(
            tunnel_label(TunnelType::ReverseTunnel, Locale::ZhCn),
            "反向隧道"
        );
        assert_eq!(
            tunnel_label(TunnelType::UsbBridge, Locale::ZhCn),
            "USB 桥接"
        );
        assert_eq!(
            tunnel_label(TunnelType::LanDirect, Locale::En),
            "LAN direct"
        );
        assert_eq!(
            tunnel_label(TunnelType::ExistingVpn, Locale::En),
            "Existing VPN"
        );
        assert_eq!(
            tunnel_label(TunnelType::ReverseTunnel, Locale::En),
            "Reverse tunnel"
        );
        assert_eq!(
            tunnel_label(TunnelType::UsbBridge, Locale::En),
            "USB bridge"
        );
    }

    #[test]
    fn tunnel_fixture_maps_summary_connection_device_and_tags() {
        let record = fixture("tunnel-http-200");
        let zh = build_overview(&record, Locale::ZhCn);
        assert!(zh.alert.is_none());
        let ids = zh
            .sections
            .iter()
            .map(|section| section.id)
            .collect::<Vec<_>>();
        assert_eq!(ids, ["summary", "connection", "device", "tags"]);

        let summary = section(&zh, "summary");
        match &field(summary, "status").value {
            Value::Status { class, description } => {
                assert_eq!(class.kind, StatusKind::Success);
                assert_eq!(class.tone, StatusTone::Success);
                assert_eq!(class.code, Some(200));
                assert_eq!(description, "响应成功");
            }
            other => panic!("unexpected status {other:?}"),
        }
        assert_eq!(
            field(summary, "duration").value,
            Value::Jump {
                text: "96 ms".into(),
                tab: 3
            }
        );
        assert!(matches!(
            &field(summary, "response_size").value,
            Value::Mono(size) if !size.is_empty()
        ));
        assert_eq!(
            field(summary, "protocol").value,
            Value::Text("HTTP/1.1 · 明文".into())
        );
        assert_eq!(
            field(summary, "disposition").value,
            Value::Text("HTTP 明文解析".into())
        );

        let connection = section(&zh, "connection");
        assert_eq!(
            field(connection, "source").value,
            Value::Text("隧道".into())
        );
        assert!(matches!(
            &field(connection, "client_addr").value,
            Value::Copy {
                mono: true,
                hover: false,
                ..
            }
        ));
        assert_eq!(
            field(connection, "encryption").value,
            Value::Text("明文".into())
        );
        assert!(matches!(
            &field(connection, "connection_id").value,
            Value::Copy { text, mono: true, hover: true, .. } if text == "conn-tunnel-http-200"
        ));

        let device = section(&zh, "device");
        assert_eq!(
            field(device, "device").value,
            Value::Text("Pixel 8 · device-pixel-8".into())
        );
        assert_eq!(
            field(device, "tunnel_type").value,
            Value::Text("局域网直连".into())
        );

        let tags = section(&zh, "tags");
        assert_eq!(
            field(tags, "tags").value,
            Value::Tags(vec![
                "fixture".into(),
                "tunnel".into(),
                "format-json".into()
            ])
        );
        assert_eq!(field(tags, "tags").edit_tab, Some(6));

        let en = build_overview(&record, Locale::En);
        assert_eq!(section(&en, "summary").title, "Summary");
        assert_eq!(
            field(section(&en, "summary"), "disposition").value,
            Value::Text("Plain HTTP inspection".into())
        );
        assert_eq!(
            field(section(&en, "connection"), "source").value,
            Value::Text("Tunnel".into())
        );
        assert_eq!(section(&en, "device").title, "Device & app");
        assert_eq!(
            field(section(&en, "device"), "tunnel_type").value,
            Value::Text("LAN direct".into())
        );
        assert_eq!(section(&en, "tags").title, "Tags & notes");
    }

    #[test]
    fn empty_values_omit_rows_and_groups() {
        let mut record = fixture("http-json-200");
        record.metadata.tags.clear();
        record.metadata.notes = None;
        record.metadata.replay_of = None;
        record.metadata.connection_id = None;
        record.metadata.inspection_mode = None;
        record.metadata.device_id = None;
        record.metadata.device_name = None;
        record.metadata.tunnel_type = None;
        record.metadata.source_app = None;
        let overview = build_overview(&record, Locale::ZhCn);
        let ids = overview
            .sections
            .iter()
            .map(|section| section.id)
            .collect::<Vec<_>>();
        assert_eq!(ids, ["summary", "connection"]);
        for (section_id, field_id) in [
            ("summary", "disposition"),
            ("summary", "request_size"),
            ("connection", "connection_id"),
            ("device", "device"),
            ("tags", "tags"),
            ("tags", "notes"),
            ("tags", "replay_of"),
        ] {
            assert!(
                !has_field(&overview, section_id, field_id),
                "{section_id}.{field_id} should be omitted"
            );
        }
        assert_eq!(
            field(section(&overview, "connection"), "encryption").value,
            Value::Text("明文".into())
        );
    }

    #[test]
    fn empty_tags_show_dash_only_when_section_exists() {
        let mut record = fixture("http-json-200");
        record.metadata.tags.clear();
        record.metadata.notes = Some("review later".into());
        let overview = build_overview(&record, Locale::ZhCn);
        let tags = section(&overview, "tags");
        assert_eq!(field(tags, "tags").value, Value::Tags(vec![]));
        assert_eq!(field(tags, "tags").edit_tab, Some(6));
        assert_eq!(
            field(tags, "notes").value,
            Value::Text("review later".into())
        );
        assert_eq!(field(tags, "notes").edit_tab, Some(7));
        assert!(field(tags, "tags").full && field(tags, "notes").full);
    }

    #[test]
    fn status_badge_tone_tracks_response_and_native_failure() {
        for (key, kind, tone) in [
            ("http-json-200", StatusKind::Success, StatusTone::Success),
            ("http-redirect-302", StatusKind::Redirect, StatusTone::Info),
            (
                "http-unauthorized-401",
                StatusKind::ClientError,
                StatusTone::Warning,
            ),
            (
                "http-servererror-500",
                StatusKind::ServerError,
                StatusTone::Danger,
            ),
        ] {
            let overview = build_overview(&fixture(key), Locale::En);
            let summary = section(&overview, "summary");
            match &field(summary, "status").value {
                Value::Status { class, .. } => {
                    assert_eq!(class.kind, kind, "{key}");
                    assert_eq!(class.tone, tone, "{key}");
                }
                other => panic!("unexpected status {other:?}"),
            }
        }

        let mut failed = fixture("connect-passthrough");
        failed.metadata.inspection_mode = None;
        failed.metadata.connection_id = None;
        let response = failed.response.as_mut().expect("response");
        response.status_code = 525;
        response.status_text.clear();
        response.headers.clear();
        failed.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
            failure: Some(proxy::timing::Failure::ClientTls),
            ..Default::default()
        }));
        let overview = build_overview(&failed, Locale::ZhCn);
        match &field(section(&overview, "summary"), "status").value {
            Value::Status { class, .. } => {
                assert_eq!(class.kind, StatusKind::ConnectClientTlsFailed);
                assert_eq!(class.tone, StatusTone::Danger);
                assert_eq!(class.code, Some(525));
            }
            other => panic!("unexpected status {other:?}"),
        }
        let alert = overview.alert.expect("failure alert");
        assert_eq!(alert.tone, AlertTone::Danger);
        assert_eq!(alert.title, "TLS 握手失败");
        assert!(
            alert.detail.contains("阶段: 客户端 TLS"),
            "{}",
            alert.detail
        );
    }

    #[test]
    fn diagnostic_headers_drive_danger_and_warning_alerts() {
        let ordinary = fixture("http-json-200");
        assert!(build_overview(&ordinary, Locale::ZhCn).alert.is_none());
        let passthrough = fixture("connect-passthrough");
        assert!(build_overview(&passthrough, Locale::ZhCn).alert.is_none());

        let mut spoofed = ordinary.clone();
        spoofed.response.as_mut().expect("response").headers.insert(
            "X-Qianlier-Tls-Error".into(),
            vec!["server says bad record".into()],
        );
        assert!(build_overview(&spoofed, Locale::En).alert.is_none());
        spoofed.response.as_mut().expect("response").status_code = 525;
        spoofed.metadata.source = TrafficSource::Capture;
        spoofed
            .response
            .as_mut()
            .expect("response")
            .headers
            .insert("X-Qianlier-Failure-Stage".into(), vec!["client-tls".into()]);
        assert!(build_overview(&spoofed, Locale::En).alert.is_none());

        let mut tls_error = fixture("connect-passthrough");
        tls_error.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
            failure: Some(proxy::timing::Failure::ClientTls),
            ..Default::default()
        }));
        tls_error
            .response
            .as_mut()
            .expect("response")
            .headers
            .insert("X-Qianlier-Tls-Error".into(), vec!["bad record".into()]);
        tls_error
            .response
            .as_mut()
            .expect("response")
            .headers
            .insert("X-Qianlier-Tls-Reason".into(), vec!["UnknownCA".into()]);
        let alert = build_overview(&tls_error, Locale::En)
            .alert
            .expect("tls alert");
        assert_eq!(alert.tone, AlertTone::Danger);
        assert_eq!(alert.title, "TLS handshake failed");
        assert_eq!(alert.tab, 8);
        assert!(
            alert.detail.contains("Reason: UnknownCA"),
            "{}",
            alert.detail
        );
        assert!(
            alert.detail.contains("Error: bad record"),
            "{}",
            alert.detail
        );

        let mut dial_error = fixture("connect-passthrough");
        dial_error.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
            failure: Some(proxy::timing::Failure::Dial),
            ..Default::default()
        }));
        let headers = &mut dial_error.response.as_mut().expect("response").headers;
        headers.insert(
            "X-Qianlier-Failure-Stage".into(),
            vec!["upstream-connect".into()],
        );
        headers.insert(
            "X-Qianlier-Tunnel-Error".into(),
            vec!["ConnectionReset".into()],
        );
        let alert = build_overview(&dial_error, Locale::ZhCn)
            .alert
            .expect("dial alert");
        assert_eq!(alert.tone, AlertTone::Warning);
        assert_eq!(alert.title, "上游连接失败");
        assert_eq!(alert.tab, 3);
        assert!(alert.detail.contains("阶段: 上游连接"), "{}", alert.detail);
        assert!(
            alert.detail.contains("隧道: ConnectionReset"),
            "{}",
            alert.detail
        );

        let mut ordinary_525 = ordinary;
        let response = ordinary_525.response.as_mut().expect("response");
        response.status_code = 525;
        response.headers.insert(
            "X-Qianlier-Tls-Error".into(),
            vec!["untrusted server header".into()],
        );
        response
            .headers
            .insert("X-Qianlier-Failure-Stage".into(), vec!["client-tls".into()]);
        assert!(build_overview(&ordinary_525, Locale::ZhCn).alert.is_none());
    }

    #[test]
    fn connection_id_truncates_display_and_copies_full_value() {
        let mut record = fixture("http-json-200");
        let full = "connection-0123456789abcdef-tail";
        record.metadata.connection_id = Some(full.into());
        let overview = build_overview(&record, Locale::ZhCn);
        match &field(section(&overview, "connection"), "connection_id").value {
            Value::Copy {
                text,
                display,
                mono,
                hover,
                details_source,
            } => {
                assert_eq!(text, full);
                assert_ne!(display, full);
                assert!(display.contains('…'));
                assert!(display.chars().count() <= 20);
                assert!(*mono && *hover && details_source.is_none());
            }
            other => panic!("unexpected connection id {other:?}"),
        }

        record.metadata.connection_id = Some("short-id".into());
        let overview = build_overview(&record, Locale::ZhCn);
        match &field(section(&overview, "connection"), "connection_id").value {
            Value::Copy { display, .. } => assert_eq!(display, "short-id"),
            other => panic!("unexpected connection id {other:?}"),
        }
    }

    #[test]
    fn tls_protocol_and_encryption_combine_version_and_cipher() {
        let record = fixture("connect-passthrough");
        let overview = build_overview(&record, Locale::ZhCn);
        let summary = section(&overview, "summary");
        assert_eq!(
            field(summary, "protocol").value,
            Value::Text("HTTP/2.0 · TLS".into())
        );
        let connection = section(&overview, "connection");
        assert_eq!(
            field(connection, "encryption").value,
            Value::Text("TLS 1.3 · TLS13_AES_128_GCM_SHA256".into())
        );
    }

    #[test]
    fn replay_link_and_raw_json_keep_full_information() {
        let mut record = fixture("http-json-200");
        record.metadata.replay_of = Some("original-session".into());
        record.metadata.notes = Some("keep me".into());
        let overview = build_overview(&record, Locale::ZhCn);
        let tags = section(&overview, "tags");
        assert_eq!(
            field(tags, "replay_of").value,
            Value::Replay {
                id: "original-session".into(),
                display: "original-session".into()
            }
        );
        let parsed: serde_json::Value =
            serde_json::from_str(&overview.raw_json).expect("raw metadata json");
        assert_eq!(parsed, serde_json::to_value(&record.metadata).unwrap());
        assert_eq!(parsed["notes"], "keep me");
    }
}
