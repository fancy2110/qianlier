//! Policy edits compare one original rule under the settings lock. Reordering,
//! editing another row or saving a different page cannot invalidate that edit.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Breakpoint,
    Rewrite,
    Local,
    Remote,
    Dns,
}
impl Kind {
    pub(super) const POLICIES: [Self; 4] = [Self::Rewrite, Self::Local, Self::Remote, Self::Dns];

    pub(super) fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Breakpoint => l.text("Breakpoint", "断点"),
            Self::Rewrite => l.text("Rewrite", "重写"),
            Self::Local => l.text("Map local", "本地映射"),
            Self::Remote => l.text("Map remote", "远程映射"),
            Self::Dns => "DNS",
        }
    }
}

pub(super) fn phase_label(phase: BreakpointPhase, l: Locale) -> &'static str {
    match phase {
        BreakpointPhase::Request => l.text("Request", "请求"),
        BreakpointPhase::Response => l.text("Response", "响应"),
        BreakpointPhase::Both => l.text("Both", "请求和响应"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Rule {
    Breakpoint(BreakpointRule),
    Rewrite(RewriteRule),
    Map(MapRule),
    Dns(DnsSpoofRule),
}

impl Rule {
    pub(super) fn new(kind: Kind) -> Job<Self> {
        // Use one proxy-generated UUID for the whole lifetime of this draft.
        let id = proxy::RewriteRule::new(String::new(), String::new()).id;
        Ok(match kind {
            Kind::Breakpoint => Self::Breakpoint(BreakpointRule {
                id,
                name: String::new(),
                url_pattern: String::new(),
                method: None,
                phase: BreakpointPhase::Request,
                enabled: true,
            }),
            // The settings DTO has a private legacy-only field.
            Kind::Rewrite => Self::Rewrite(
                serde_json::from_value(serde_json::json!({
                    "id":id,"name":"","url_pattern":"","enabled":true
                }))
                .map_err(|e| e.to_string())?,
            ),
            Kind::Local | Kind::Remote => Self::Map(MapRule {
                id,
                name: String::new(),
                url_pattern: String::new(),
                enabled: true,
                map_type: if kind == Kind::Local {
                    MapType::Local
                } else {
                    MapType::Remote
                },
                target: String::new(),
            }),
            Kind::Dns => Self::Dns(DnsSpoofRule {
                id,
                name: String::new(),
                host_pattern: String::new(),
                target_ip: String::new(),
                enabled: true,
            }),
        })
    }

    pub(super) fn row(&self) -> Row<'_> {
        match self {
            Self::Breakpoint(r) => Row::Breakpoint(r),
            Self::Rewrite(r) => Row::Rewrite(r),
            Self::Map(r) => Row::Map(r),
            Self::Dns(r) => Row::Dns(r),
        }
    }

    pub(super) fn set_enabled(&mut self, enabled: bool) {
        match self {
            Self::Breakpoint(r) => r.enabled = enabled,
            Self::Rewrite(r) => r.enabled = enabled,
            Self::Map(r) => r.enabled = enabled,
            Self::Dns(r) => r.enabled = enabled,
        }
    }

    pub(super) fn validate(&self, l: Locale) -> Job<()> {
        let row = self.row();
        if row.name().trim().is_empty() || row.pattern().trim().is_empty() {
            return Err(l
                .text(
                    "Enter a name and a pattern. Use * to match all URLs.",
                    "请填写名称和匹配模式。用 * 匹配所有网址。",
                )
                .into());
        }
        if row.pattern().starts_with('^') && row.pattern().ends_with('$') {
            regex::Regex::new(row.pattern()).map_err(|e| e.to_string())?;
        }
        if let Some(method) = row.method() {
            method
                .parse::<proxy::reexports::Method>()
                .map_err(|_| l.text("Invalid HTTP method.", "HTTP 方法无效。"))?;
        }
        match self {
            Self::Breakpoint(_) => {}
            Self::Rewrite(rule) => {
                if rule.actions.is_empty() {
                    return Err(l.text("Add a rewrite action.", "请添加重写动作。").into());
                }
                for action in &rule.actions {
                    validate_action(action, l)?;
                }
            }
            Self::Map(rule) => match rule.map_type {
                MapType::Remote => validate_url(&rule.target, l)?,
                MapType::Local => {
                    if !std::path::Path::new(&rule.target).is_file() {
                        return Err(l
                            .text("Choose an existing local file.", "请指定已有的本地文件。")
                            .into());
                    }
                }
            },
            Self::Dns(rule) => {
                rule.target_ip.parse::<std::net::IpAddr>().map_err(|_| {
                    l.text(
                        "Enter an IPv4 or IPv6 address.",
                        "请输入 IPv4 或 IPv6 地址。",
                    )
                })?;
            }
        }
        Ok(())
    }
}

fn validate_url(url: &str, l: Locale) -> Job<()> {
    if url.parse::<proxy::reexports::Uri>().is_ok_and(|uri| {
        matches!(uri.scheme_str(), Some("http" | "https"))
            && uri.host().is_some_and(|h| !h.is_empty())
    }) && !url.contains('#')
    {
        Ok(())
    } else {
        Err(l
            .text(
                "Enter an absolute HTTP or HTTPS URL without a fragment.",
                "请输入不带片段的完整 HTTP 或 HTTPS 网址。",
            )
            .into())
    }
}

fn validate_action(action: &RewriteAction, l: Locale) -> Job<()> {
    use RewriteAction::*;
    match action {
        SetHeader { name, .. } | RemoveHeader { name } => {
            let value = match action {
                SetHeader { value, .. } => value.as_str(),
                _ => "",
            };
            proxy::reexports::Request::builder()
                .header(name.as_str(), value)
                .body(())
                .map_err(|_| l.text("Invalid HTTP header.", "HTTP 标头无效。"))?;
            Ok(())
        }
        SetQuery { key, .. } | RemoveQuery { key } => {
            let value = match action {
                SetQuery { value, .. } => value.as_str(),
                _ => "",
            };
            if key.is_empty()
                || key.contains(['&', '=', '#'])
                || value.contains(['&', '#'])
                || format!("/?{key}={value}")
                    .parse::<proxy::reexports::Uri>()
                    .is_err()
            {
                return Err(l
                    .text(
                        "Enter a query key and URL-encode special characters.",
                        "请填写查询参数名，并对特殊字符进行 URL 编码。",
                    )
                    .into());
            }
            Ok(())
        }
        SetStatus { code } if !(100..=599).contains(code) => Err(l
            .text("Use a status from 100 to 599.", "状态码范围为 100 至 599。")
            .into()),
        SetUrl { url } => validate_url(url, l),
        SetStatus { .. } | SetBody { .. } => Ok(()),
    }
}

#[derive(Clone, Copy)]
pub(super) enum Row<'a> {
    Breakpoint(&'a BreakpointRule),
    Rewrite(&'a RewriteRule),
    Map(&'a MapRule),
    Dns(&'a DnsSpoofRule),
}
impl<'a> Row<'a> {
    // Position is used only to read the visible range of this frame.
    // Listeners and persisted edits always carry the stable rule ID.
    pub(super) fn at(s: &'a DaoSettings, bp: bool, ix: usize) -> Option<Self> {
        if bp {
            return s.breakpoint_rules.get(ix).map(Self::Breakpoint);
        }
        if let Some(r) = s.rewrite_rules.get(ix) {
            return Some(Self::Rewrite(r));
        }
        let ix = ix - s.rewrite_rules.len();
        if let Some(r) = s.map_rules.get(ix) {
            return Some(Self::Map(r));
        }
        s.dns_spoof_rules.get(ix - s.map_rules.len()).map(Self::Dns)
    }
    pub(super) fn all(s: &'a DaoSettings, breakpoints: bool) -> impl Iterator<Item = Self> {
        s.breakpoint_rules
            .iter()
            .filter(move |_| breakpoints)
            .map(Self::Breakpoint)
            .chain(
                s.rewrite_rules
                    .iter()
                    .map(Self::Rewrite)
                    .chain(s.map_rules.iter().map(Self::Map))
                    .chain(s.dns_spoof_rules.iter().map(Self::Dns))
                    .filter(move |_| !breakpoints),
            )
    }
    pub(super) fn kind(self) -> Kind {
        match self {
            Self::Breakpoint(_) => Kind::Breakpoint,
            Self::Rewrite(_) => Kind::Rewrite,
            Self::Map(r) if r.map_type == MapType::Local => Kind::Local,
            Self::Map(_) => Kind::Remote,
            Self::Dns(_) => Kind::Dns,
        }
    }
    pub(super) fn owned(self) -> Rule {
        match self {
            Self::Breakpoint(r) => Rule::Breakpoint(r.clone()),
            Self::Rewrite(r) => Rule::Rewrite(r.clone()),
            Self::Map(r) => Rule::Map(r.clone()),
            Self::Dns(r) => Rule::Dns(r.clone()),
        }
    }
    pub(super) fn id(self) -> &'a str {
        match self {
            Self::Breakpoint(r) => &r.id,
            Self::Rewrite(r) => &r.id,
            Self::Map(r) => &r.id,
            Self::Dns(r) => &r.id,
        }
    }
    pub(super) fn name(self) -> &'a str {
        match self {
            Self::Breakpoint(r) => &r.name,
            Self::Rewrite(r) => &r.name,
            Self::Map(r) => &r.name,
            Self::Dns(r) => &r.name,
        }
    }
    pub(super) fn pattern(self) -> &'a str {
        match self {
            Self::Breakpoint(r) => &r.url_pattern,
            Self::Rewrite(r) => &r.url_pattern,
            Self::Map(r) => &r.url_pattern,
            Self::Dns(r) => &r.host_pattern,
        }
    }
    pub(super) fn method(self) -> Option<&'a str> {
        match self {
            Self::Breakpoint(r) => r.method.as_deref(),
            Self::Rewrite(r) => r.method.as_deref(),
            _ => None,
        }
    }
    pub(super) fn enabled(self) -> bool {
        match self {
            Self::Breakpoint(r) => r.enabled,
            Self::Rewrite(r) => r.enabled,
            Self::Map(r) => r.enabled,
            Self::Dns(r) => r.enabled,
        }
    }
    pub(super) fn target(self) -> &'a str {
        match self {
            Self::Map(r) => &r.target,
            Self::Dns(r) => &r.target_ip,
            _ => "",
        }
    }
}

#[derive(Clone)]
pub(super) struct Change {
    pub before: Option<Rule>,
    pub after: Option<Rule>,
}
impl Change {
    fn current(&self, s: &DaoSettings) -> Job<Option<Rule>> {
        let key = self
            .before
            .as_ref()
            .or(self.after.as_ref())
            .ok_or("Missing rule")?
            .row();
        let mut rows = Row::all(s, key.kind() == Kind::Breakpoint).filter(|row| {
            row.id() == key.id() && std::mem::discriminant(row) == std::mem::discriminant(&key)
        });
        let current = rows.next().map(Row::owned);
        if rows.next().is_some() {
            return Err("Duplicate rule ID".into());
        }
        Ok(current)
    }

    pub(super) fn committed(&self, s: &DaoSettings) -> bool {
        self.current(s).is_ok_and(|r| r == self.after)
    }

    pub(super) fn apply(&self, s: &mut DaoSettings, l: Locale) -> Job<()> {
        if self.current(s)? != self.before {
            return Err(l
                .text(
                    "This rule changed elsewhere. Reopen it before saving.",
                    "规则已在其他位置更改，请重新打开后再保存。",
                )
                .into());
        }
        if let Some(rule) = &self.after {
            // A disappeared local file or malformed legacy action must never
            // prevent disabling an existing rule.
            let disabling = self.before.as_ref().is_some_and(|old| {
                let mut off = old.clone();
                off.set_enabled(false);
                &off == rule
            });
            if !disabling {
                rule.validate(l)?;
            }
        }
        match (&self.before, &self.after) {
            (_, Some(Rule::Breakpoint(r))) => upsert(&mut s.breakpoint_rules, r, |v| &v.id),
            (_, Some(Rule::Rewrite(r))) => upsert(&mut s.rewrite_rules, r, |v| &v.id),
            (_, Some(Rule::Map(r))) => upsert(&mut s.map_rules, r, |v| &v.id),
            (_, Some(Rule::Dns(r))) => upsert(&mut s.dns_spoof_rules, r, |v| &v.id),
            (Some(Rule::Breakpoint(r)), None) => s.breakpoint_rules.retain(|v| v.id != r.id),
            (Some(Rule::Rewrite(r)), None) => s.rewrite_rules.retain(|v| v.id != r.id),
            (Some(Rule::Map(r)), None) => s.map_rules.retain(|v| v.id != r.id),
            (Some(Rule::Dns(r)), None) => s.dns_spoof_rules.retain(|v| v.id != r.id),
            (None, None) => return Err("Missing rule".into()),
        }
        Ok(())
    }
}
fn upsert<T: Clone>(items: &mut Vec<T>, rule: &T, id: impl Fn(&T) -> &str) {
    if let Some(item) = items.iter_mut().find(|v| id(v) == id(rule)) {
        item.clone_from(rule);
    } else {
        items.push(rule.clone());
    }
}
