# Icon Resources, Shared Status Semantics, and Text-to-Icon Audit

This document is the implementation contract for session-list item I2 (Orca item 355)
and the input for the row/tree integration items (#356 / #357). It records:

1. Icon resources, licensing, and offline rendering evidence.
2. The shared pure-function status table used by rows, tree buckets, and accessible names.
3. The per-page text-to-icon audit checklist (no batch UI conversion in I2).
4. Narrow-column (`19rem`) width budgets.

Baseline: `main` at `803cb9c`, `gpui-kit =1.1.0`. This change does not alter
`inspector/list.rs` row layout, `inspector/tree.rs` tree algorithms, the HTTPS
decryption policy (`mitm_policy`, `tunnel.rs` authorization), or the frozen
TypeScript DTOs.

## 1. Icon resources

### 1.1 Source and reuse

- `desktop/src/ui.rs` already aliases `gpui_kit::assets::IconName` as `Glyph` and
  defines `icon()` / `icon_button()`. All status semantics reuse this path; no
  parallel application-wide `AppIcon` enum and no new SVG files are added.
- `WorkbenchIcons` (`gpui_kit::assets::icon_assets!`) embeds selected SVG bytes at
  compile time with `include_bytes!`. `icon()` reads `WorkbenchIcons` first and
  falls back to `Icon::new(glyph)` through the application asset source.
- `desktop/src/main.rs` registers `gpui_kit::assets::AllAssets` (RustEmbed over
  every `assets/icons/*.svg`).
- `gpui-kit-assets-1.1.0/build.rs` scans `assets/icons/*.svg` and generates the
  complete `IconName` enum; the `gpui-kit` default `assets` feature enables
  `gpui-kit-assets/bundled`.
- `WorkbenchIcons` now embeds every state glyph added for this table:
  `CircleCheck`, `CircleArrowRight`, `TriangleAlert`, `CircleX`, `ShieldCheck`,
  `ShieldOff`, `ShieldAlert`, `Unplug`, `PlugZap`, `Braces`, `Eye`, `EyeOff`
  (existing: `Clock`, `LockOpen`, `RotateCw`, `Smartphone`, `Globe`,
  `CircleAlert`, `ArrowLeftRight`, `Shield`, `Lock`).

### 1.2 Licensing

`gpui-kit-assets-1.1.0/LICENSE-LUCIDE` contains:

- Lucide ISC license (Copyright (c) 2026 Lucide Icons and Contributors).
- MIT license for the subset derived from Feather (Copyright (c) 2013-present
  Cole Bemis), with an explicit list of Feather-derived icon names.

Both licenses require the copyright and permission notices to accompany copies
or substantial portions. Do not copy SVG files out of the crate without carrying
`LICENSE-LUCIDE`; keep the crate license file when vendoring or redistributing
assets.

Among the 17 candidate names, `Smartphone` is explicitly in the Feather-derived
list; the `CircleX` / `TriangleAlert` families correspond to the listed Feather
names `x-circle` / `alert-triangle`; the remaining available candidates are
Lucide ISC icons. `Unlock` is absent from the 1.1.0 catalog (no `unlock.svg`).

### 1.3 Candidate mapping (17 names)

| Candidate | In `gpui-kit-assets` 1.1.0 | Embedded in `WorkbenchIcons` | Use in this status table |
|---|---:|---:|---|
| `CircleCheck` | yes | added | HTTP 2xx/204/304 (not a redirect) |
| `CircleArrowRight` | yes | added | HTTP 3xx redirects other than 304 |
| `TriangleAlert` | yes | added | HTTP 4xx, interrupted transfer, mixed CONNECT failures |
| `CircleX` | yes | added | Generic HTTP 5xx, including ordinary HTTP 525 |
| `LockOpen` | yes | existing | Native `ConnectDecrypted`; substitute for `Unlock` |
| `ShieldCheck` | yes | added | Reserved for trusted-certificate detail; not used for "decrypted" |
| `ShieldOff` | yes | added | Native `ConnectPassthrough` (not decrypted) |
| `ShieldAlert` | yes | added | Native `ConnectClientTlsFailed` (local 525) |
| `Unplug` | yes | added | Native `ConnectDialFailed` (passthrough upstream dial) |
| `PlugZap` | yes | added | Reserved for retry/reconnect actions; not a failure status |
| `RotateCw` | yes | existing | Replay marker |
| `Smartphone` | yes | existing | Device tunnel |
| `Globe` | yes | existing | Plain HTTP/scheme and DNS tool; never a diagnosis |
| `Braces` | yes | added | Body format/source/JSON view only; **never** proof of decoding |
| `Eye` | yes | added | Explicit decode-success evidence (detail) only |
| `EyeOff` | yes | added | Body not captured / explicit decode failure |
| `Unlock` | **missing** | — | Substitute `LockOpen` (or `ShieldOff` for passthrough); no new SVG |

The semantic mapping lives in `desktop/src/ui.rs::state_glyph` and maps the
status-only `qianlier::model::status::StateGlyph` enum to `Glyph`. It is not an
application icon enum.

### 1.4 Offline and release rendering evidence

- Debug sandbox first frame: `icon()` calls `WorkbenchIcons.load(glyph.path())`,
  which returns `Cow::Borrowed` bytes compiled into the binary by
  `icon_assets!`; it never touches the filesystem or network.
- Release: `main.rs` registers `AllAssets`, and `WorkbenchIcons` embeds the same
  bytes for the status glyphs.
- Automated evidence: `desktop/src/ui.rs::tests::every_state_glyph_is_embedded_for_offline_first_frame`
  iterates every `StateGlyph`, asserts the mapped `Glyph` is in `Glyph::ALL`,
  and asserts both `WorkbenchIcons.load` and `AllAssets.load` return non-empty
  bytes. `unlock_has_no_asset_and_uses_existing_substitutes` records the missing
  `Unlock` asset and the `LockOpen`/`ShieldOff` substitutes.
- Manual verification for release/sandbox: run
  `cargo test --locked -p qianlier-desktop ui::tests` and
  `cargo build --locked -p qianlier-desktop`, then launch the app with network
  access disabled and inspect the first painted frame. No screenshot is captured
  by I2; the automated byte check is the regression gate.

## 2. Shared status table

Owning code:

- `backend/src/model/status.rs`: pure classification, native stage extraction,
  bucket aggregation, content state, listener readout, unit tests.
- `backend/src/model/traffic.rs`: `TrafficListRecord.connection_stage`
  (`#[serde(skip)]`) extracted in `from_proxy`.
- `desktop/src/inspector.rs`: `Row.connection_stage` populated from
  `ConnectionStage::from_proxy` in `hot_summary` and copied from
  `TrafficListRecord.connection_stage` in `cold_summary`.
- `desktop/src/inspector/status.rs`: `Row::status_class`, `Row::content_class`,
  `Row::status_a11y`, listener readout helpers, hot/cold parity tests.

### 2.1 Trusted native stage

`ConnectionStage::from_proxy` uses only native fields:

- method `CONNECT`;
- `timing.network.failure == ClientTls` → `ConnectClientTlsFailed`;
- `timing.network.failure == Dial` → `ConnectDialFailed`;
- `metadata.inspection_mode == HttpsMitm` → `ConnectDecrypted`;
- `metadata.inspection_mode == TlsPassthrough` (without a tunnel failure) →
  `ConnectPassthrough`;
- `inspection_mode == None` and `metadata.connection_id == record.id` →
  `ConnectAccepted`;
- anything else → `None`.

TLS intent, ordinary response headers (`X-Qianlier-*`), HAR tags, and an empty
path are never sufficient. HAR import drops `connection_id`, `inspection_mode`
and native timing, so a round-tripped CONNECT 525 becomes an ordinary HTTP 525
and is not shown as a local certificate/TLS diagnosis.

`hot_summary` and `cold_summary` share the extraction and classification; both
`TrafficListRecord::from_proxy` and `hot_summary` call
`ConnectionStage::from_proxy`. The stage field is skipped by serde, so the frozen
TypeScript list DTO is unchanged.

### 2.2 Status classification

`classify_status(StatusEvidence) -> StatusClass { kind, glyph, tone, code, shape_hint }`
classifies the native stage first, then the response category. `code` always
keeps the exact HTTP code (including local 525 and the 200 sent before a
passthrough dial failure). `shape_hint` marks states that need a shape cue in
addition to color.

| Evidence | `StatusKind` | Glyph | Tone | Code | Notes |
|---|---|---|---|---|---|
| Native CONNECT client TLS failure | `ConnectClientTlsFailed` | `ShieldAlert` | Danger | 525 | Not generic 5xx, not green 200, not "certificate rejected" |
| Native passthrough dial failure | `ConnectDialFailed` | `Unplug` | Danger | 200 | Keeps 200 for filters, but never success/green |
| Native CONNECT accepted (negotiating) | `ConnectAccepted` | `Clock` | Neutral | 200 | Mutually exclusive with the next two |
| Native CONNECT decrypted | `ConnectDecrypted` | `LockOpen` | Info | 200 | Does not imply an inner request/response |
| Native CONNECT passthrough | `ConnectPassthrough` | `ShieldOff` | Neutral | 200 | Not decrypted, normal policy outcome |
| HTTP 101 | `SwitchingProtocols` | `ArrowLeftRight` | Info | 101 | Never shown as waiting/Clock |
| HTTP 1xx (other) | `Informational` | `CircleAlert` | Info | exact | Interim response |
| HTTP 2xx incl. 204/205 | `Success` | `CircleCheck` | Success | exact | No body expected for 204/205 |
| HTTP 304 | `NotModified` | `CircleCheck` | Info | 304 | Never shown as redirect/`CircleArrowRight` |
| HTTP 3xx other | `Redirect` | `CircleArrowRight` | Info | exact | |
| HTTP 4xx | `ClientError` | `TriangleAlert` | Warning | exact | Shape hint |
| HTTP 5xx incl. ordinary 525 | `ServerError` | `CircleX` | Danger | exact | Ordinary HTTP 525 never points to a root certificate |
| Response status + native transfer failure | `Interrupted` | `TriangleAlert` | Warning | exact | e.g. 200 with interrupted download; not success |
| No status, streaming | `Pending` | `Clock` | Neutral | — | |
| No status, not streaming | `NoResponse` | `CircleAlert` | Warning | — | Shape hint |
| Unknown code (e.g. 0) | `Unknown` | `CircleAlert` | Warning | exact | Shape hint |

`common_status(&[StatusClass])` produces tree-bucket status: same kind keeps the
code only when all members agree; mixed native CONNECT failures collapse to
`ConnectFailed` (`TriangleAlert` Danger, no code) so a bucket never blames a
specific cause; other mixed buckets return `None` for a neutral count.

### 2.3 Content state

`classify_content(ContentEvidence) -> ContentClass { state, glyph, tone, evidenced }`
only reports evidenced states. `ContentEvidence::from_measurement` maps the list
projection; `decode` defaults to `Unknown` because list summaries cannot prove
decoding.

| Evidence | `ContentState` | Glyph | Tone | Notes |
|---|---|---|---|---|
| HEAD, CONNECT/TUNNEL, 1xx, 204, 205, 304 | `NoBodyExpected` | None | Neutral | Never reported as missing/truncated/error; CONNECT/TUNNEL establish a tunnel, not an HTTP body |
| `pending` | `Pending` | `Clock` | Neutral | |
| `truncated` | `Truncated` | `TriangleAlert` | Warning | |
| `missing` | `Missing` | `EyeOff` | Warning | |
| Explicit decode failure | `DecodeFailed` | `EyeOff` | Danger | Detail/other explicit evidence only |
| Explicit decode success | `Decoded` | `Eye` | Success | Detail/other explicit evidence only |
| `encoded` only | `Encoded` | None | Neutral | Encoding present; decoding unknown |
| No flags | `Unknown` | None | Neutral | `evidenced = false`; never drawn as success |

`Braces` is not used for decode status; unknown is never rendered as success.

### 2.4 Listener switch readout

`classify_listener(ListenerEvidence { saved_listed, runtime_listed })` is
independent of historical rows (`runtime_listed: None` when the proxy is stopped
or runtime policy is unknown):

| Saved | Runtime | `ListenerState` | Label (zh) | A11y summary |
|---:|---|---|---|---|
| false | None/false | `NotListed` | 监听 | 未加入 HTTPS 解密白名单 |
| true | None/true | `Listed` | 已加入 | 已加入，仅影响新连接 |
| true | false | `RestartRequired` | 需重启生效 | 已保存，需重启代理生效 |
| false | true | `RemovedPendingRestart` | 已移除 · 需重启 | 已移除，需重启代理生效 |

Desktop helpers: `listener_state`, `listener_pressed`, `listener_label`,
`listener_a11y`. The toggle never writes back into historical row status.

### 2.5 Accessible names

`Row::status_a11y(locale)` builds the accessible status phrase from the same
`StatusClass` and `ContentClass` used for glyphs, prefixed with compact method and
exact code. Examples:

- `CONNECT 525 · 客户端 TLS 握手失败（本地代理阶段，未解密）`
- `CONNECT 200 · 上游 TCP 连接失败（直通拨号失败）`
- `CONNECT 200 · 已解密；不代表已收到内层请求或响应`
- `GET 304 · 资源未修改；无正文`
- `GET 101 · 协议升级`
- `GET 525 · 服务端错误` (no certificate/root wording)

Tests assert forbidden wording (e.g. no `证书`/`根证书`/`certificate`/`root` for
generic 525 and native TLS failure, no `成功`/`success` for decrypted or dial
failure, no `等待`/`waiting` for 101, no `重定向`/`redirect` for 304, and no
truncated/missing/error note for HEAD/204/304).

## 3. Text-to-icon audit checklist

Scope: checklist only. I2 does not batch-convert these controls; later page tasks
execute them. Each page lists `Keep text`, `Change to icon button`, and `Defer`.
Accessibility requirement for every icon-only control: localized `accessibility_label`
and tooltip, keyboard activation, disabled/toggled state exposed; danger actions
keep text confirmation.

### 3.1 Global shell (title bar, rail, footer, notifications)

- **Keep text**: brand `Qianlier · route`; locale `中/EN` button; rail `Tools/工具`
  section label; footer `host:port` and status text (`运行中/已停止/需重启`),
  dropped count, timeout message, `Selected #n`; notification card title/detail/
  recovery text; empty states.
- **Change to icon button**: none remaining (system proxy, run/stop, GitHub, theme,
  bell, notification close/fold are already icon buttons with labels).
- **Defer**: compact footer dropped count as icon + count; notification
  `View report`/recovery buttons remain text because they are stateful/destructive.

### 3.2 Proxy — session list

- **Keep text**: session count/ratio, filter summary, device picker name, search
  input text, group title/count/+N, host/path primary text, duration/size numbers,
  exact status code (always readable), tooltips with full URL/error detail.
- **Change to icon button**: group host listening toggle (`已加入/监听` text →
  `Shield`/`LockOpen` toggle with `ListenerState` readout, tooltip and a11y);
  passthrough row allowlist action (`Add to allowlist/Listed` text →
  `LockOpen`/`Check` icon button; the detail notice now uses a compact
  `ShieldOff` header plus a `Switch` bound to the same `ListenerState`, with the
  new-connection-only note in its tooltip/a11y name); row CONNECT state text
  (`TLS 已建立/TLS 握手失败/直通/隧道错误`) → shared `StateGlyph` (not a button;
  icon-only status with `status_a11y`); row tail SSL state icon from
  `status_class` rather than separate `Lock/LockOpen` inference.
- **Defer**: `+N` badge count; filters menu labels; group added `+N` text; replay
  thread labels. Narrow column: exact code and method remain readable for abnormal
  rows; hide duration/size first (see §4).

### 3.3 Proxy — detail header, tabs, body view, network tools

- **Keep text**: detail tab labels (Request/Response/Overview/Timing/GraphQL/
  WebSocket/Tags/Notes); method/URL/status/duration heading; target expansion
  text; compact passthrough notice labels (`TLS 透传`/`未解密` + host);
  `ssl-feedback` message; body format names
  (Pretty/Raw/Hex/JSON); `Wrap` until a semantic icon exists; `Go to line`;
  `View earlier 200 response`; source tree node labels; network stats/DNS/load
  labels, metrics, and explanations; replay editor fields/actions.
- **Change to icon button**: `Show/Hide headers` toggle → chevron/list icon button
  with `aria_expanded`; stats help toggle → `CircleAlert` icon button with
  tooltip (if retained); DNS `Look up/Retry` and load `Start test/Stop` remain
  text if they carry confirmation/state (do not convert in this pass).
- **Defer**: `Copy headers/body/hex`, `View full headers`, `Find in body`, replay,
  favorite, copy URL, more, back, prev/next are already icon buttons. Narrow:
  compact header uses icons for back/copy/replay/favorite/more; keep status code
  exact and add shared state glyph from `status_class`.

### 3.4 Proxy — body view and replay

- **Keep text**: body notices (`Body not retained`, `Empty body`, `304 Not
  modified`, `No response`), decoded-size captions, replay request/response
  labels, credential confirmation text, retry/warning text.
- **Change to icon button**: none in I2; candidate later: `Wrap` (needs a
  dedicated icon), `Body format` (menu with icon + text).
- **Defer**: replay send/cancel/retry/compare controls; keep destructive/credential
  confirmations as text.

### 3.5 Capture

- **Keep text**: interface selector name, promiscuous label (switch label hidden
  in narrow already with tooltip), BPF filter field, capture metrics, packet table
  headers, packet detail decoder tabs/labels, truncated byte text.
- **Change to icon button**: none; refresh, clear, start/stop capture, back, copy
  hex, maximize are already icon buttons with labels/tooltips.
- **Defer**: packet detail decoder labels; protocol/source/destination text.

### 3.6 Breakpoints and Rewrite (rules)

- **Keep text**: `Enable breakpoints` checkbox; rule-type filter segments (narrow
  already shortens + tooltip); rule name/pattern/action text; `Throttle & cache`
  labels, speed profile segments, no-cache/throttle checkboxes; rule editor kind
  selector and action-type buttons; `Save/Delete rule/Enabled` (destructive/primary).
- **Change to icon button**: rule row `Edit…` → `Pencil` icon button with a11y
  including rule name; `New …` primary action may become `Plus` icon button with
  tooltip naming the rule kind (keep text for the multi-type menu trigger).
- **Defer**: `More rule types` is already `ChevronDown`; filter segments need text
  to disambiguate rule kinds.

### 3.7 Scripts

- **Keep text**: script example segments, name/scope fields, `Cancel/Save/Dry run`,
  `Delete…` (destructive confirmation), `Editor/Preview` switch in short windows,
  `Run automatically` and `Body, cookies and credentials` checkboxes, permission
  review text and confirmation buttons.
- **Change to icon button**: script list row `Edit…` → `Pencil` icon button with
  a11y/tooltip including script name; `script-back`/`script-cancel` can use
  `ArrowLeft`/`X` icon buttons only if the confirmation flow keeps explicit text.
- **Defer**: short-window `Editor/Preview` switch (text avoids ambiguity).

### 3.8 Devices and VPN

- **Keep text**: gateway host/port fields, LAN addresses, pairing code/expiry,
  device names/status/revocation labels, `Stop gateway…`, `Pair device`, `Retry`,
  `Retry save`, `VPN diagnostics` (semantic unclear without label), VPN
  description list labels and `Connected/Detected` states.
- **Change to icon button**: none required now; copy address/link/certificate,
  refresh, back, and device actions are already icon buttons with labels.
- **Defer**: `VPN diagnostics` (candidate `Activity` icon with tooltip, but keep
  text in I2 to avoid ambiguity); certificate trust actions remain text.

### 3.9 Settings

- **Keep text**: page tabs (Connection/Bodies & disk/CA/System proxy), network
  mode radios, field labels/values, HTTPS allowlist heading/help/host names,
  `Save all` (primary), CA trust verdict and `Export certificate…/Install and
  trust…/Remove trust…/Replace root…` (security/destructive confirmations),
  system proxy `Enable…/Restore settings/Diagnostics…/Refresh/Restore` (system
  changes/recovery), storage fields.
- **Change to icon button**: `Add host` → `Plus` icon button with a11y; per-host
  `Remove` → `X`/`Trash` icon button with a11y including the host; service picker
  refresh/close are already icon buttons.
- **Defer**: page tabs and CA action labels; do not convert destructive trust
  actions to icons.

### 3.10 Narrow-column and accessibility notes (all pages)

- At `< 45rem` viewport the proxy switches to single-pane with a back arrow; keep
  that icon button and its localized label.
- Icon-only row/group actions need at least a 20×20 px hit area (`size_5`) inside
  the 26–28 px row; do not let the row click handler swallow button clicks
  (`cx.stop_propagation()` as current listeners do).
- Do not rely on color alone: `shape_hint` / glyph shape must distinguish states
  with color disabled; toggles expose `toggled`/`aria_expanded` and disabled state.
- Tooltips are supplementary; the same information must be available through
  accessible labels and keyboard-reachable menus/detail panes.
- Danger operations (delete, stop gateway, remove trust, credential send) keep
  explicit text confirmation.

## 4. Narrow column (`19rem`) width budgets

Assumptions for #356 / #357:

- `1rem = 16px`; pane minimum is `19rem = 304px` (`list.rs` clamps sidebar to
  `rem * 19.0`). Scale linearly if `rem_size` differs.
- Row height 26–28 px; `unit(1) = 1px` at 16 px rem.
- Implemented horizontal insets: left `6 + 12 * depth`, right `8`, gap `4`.
- Mono advance ≈ `0.6em`: method at 10 px (7 chars `CONNECT`/`OPTIONS` ≈ 42 px →
  reserve 44 px; `DELETE` ≈ 36 px; `GET` ≈ 18 px); exact code at 11 px (3 digits
  ≈ 20 px → reserve 24 px); duration/size at 11 px (e.g. `123 ms` ≈ 40 px →
  reserve 48 px).
- Status icon `14px` (`ui::icon` default), tail icons `12px` (`size_3`), star /
  icon-button hit area `20px` (`size_5`).
- Full status cluster = icon 14 + gap 4 + method 44 + gap 4 + code 24 = **90px**.
  Compact cluster (status icon + code only) = 14 + 4 + 24 = **42px**.
- Tail cluster: primary (SSL state 12 + replay 12 + star hit 20 + 2 gaps 8) =
  **52px**; adding device 12 + listening toggle hit 20 + 2 gaps 8 = **92px** total;
  duration/size text adds **48px**.

Usable width = `304 - (6 + 12*depth) - 8`. Remaining after status cluster, with a
96 px minimum for primary text (≈ 7 chars + ellipsis at 13 px):

| Depth | Left inset | Usable | After full cluster (90) | Tail budget (full cluster) | After compact cluster (42) | Tail budget (compact) |
|---:|---:|---:|---:|---:|---:|---:|
| 0 | 6 | 290 | 200 | 104 | 248 | 152 |
| 1 | 18 | 278 | 188 | 92 | 236 | 140 |
| 2 | 30 | 266 | 176 | 80 | 224 | 128 |
| 3 | 42 | 254 | 164 | 68 | 212 | 116 |
| 4 | 54 | 242 | 152 | 56 | 200 | 104 |
| 5 | 66 | 230 | 140 | 44 | 188 | 92 |
| 6 (max tree leaf) | 78 | 218 | 128 | 32 | 176 | 80 |

Budget rules derived from the table:

- Always keep: indent/chevron, status icon (14), exact code (24), primary target
  text ≥ 96 px. Exact code stays visible for every row.
- Keep method (44) for abnormal/non-ordinary rows (native CONNECT states, 1xx,
  3xx, 4xx, 5xx, interrupted, no response, unknown) at all depths; for ordinary
  2xx rows the method may collapse into the compact cluster when tail budget
  would fall below 52 px, with method still in tooltip and `status_a11y`.
- Tail priority: (1) SSL/state icon 12, (2) favorite hit 20, (3) replay 12,
  (4) listening toggle hit 20 (group rows), (5) device icon 12, (6) duration/size
  text 48, (7) secondary badges. Drop duration/size first; at depth ≥ 2 drop
  device label (keep icon), at depth ≥ 5 prefer compact status cluster and hide
  replay/star into the row menu if needed.
- Group row budget (depth 0): usable 290; chevron 14 + gap 4 = 18; title flexible;
  count reserve 32; added `+N` reserve 24; listener toggle hit 20 + gap 4 = 24.
  At depth 5 group row: usable 230 − 18 − 32 = 180 px for title before the
  depth-0-only listener toggle.
- Icon hit areas: 20×20 px minimum (`size_5`), 24×24 px preferred when row height
  is 28 px; keep `pr_3`-equivalent trailing space out of the budget above (right
  inset is 8 px instead of the current 12 px).

### 4.1 Implemented row contract (#356 / #357)

`desktop/src/inspector/list.rs` consumes the shared table directly:

- Rows are flat and full width inside the list surface. Proxy host, path and leaf rows
  share one unit-based height (`26` in short windows, `28` otherwise). Per-row radius
  is gone; selection paints the full-row background plus a 2 px left edge bar that
  does not consume layout. Capture rows keep their previous geometry.
- Order: `[indent/chevron] [status icon] [method + exact code] [target flex_1]
  [tail: SSL / content / replay / device / allowlist / favorite] [duration · size]`.
  The status icon is `ui::state_glyph(status.glyph)` colored by `ui::state_color`;
  the code is always shown and keeps the exact status code. The method column may
  collapse only for ordinary `Success` / `NotModified` rows when the tail budget
  would fall below the primary minimum; abnormal rows always keep the method.
- Width fitting uses the 19 rem budget: `ROW_PRIMARY_MIN = 96`, `ROW_TAIL_MAX = 112`,
  `ROW_META_WIDTH = 96`, `ROW_META_COMPACT_WIDTH = 48`. Duration/size collapses first
  from both (`12 ms · 2.0 KB`) to one compact value (`12 ms` or the size) and then to
  none, followed by device, replay, content, allowlist and SSL icons (favorite stays),
  and finally the ordinary-row method. The tail cluster is capped with
  `max_w(unit(112.))`.
- CONNECT and TUNNEL rows show `host:port` as the target. The former
  `TLS 握手失败 / 直通 / TLS 已建立 / Tunnel error / TLS tunnel` text placeholders are
  gone; the status icon, hover card (tooltip) and `status_a11y` carry that meaning.
- Path shortening happens only when all ancestor group rows are still on screen and
  the host group has no mixed port, mixed scheme or same-name leaf ambiguity.
  Pinned rows always show full context. The fixed host suffix keeps the trailing DNS
  labels and port; the fixed path tail keeps the last path segment (16-char cap).
  Mixed ports show explicit effective ports; mixed schemes add a `scheme://` prefix.
- Row accessible names read compact method, exact code, full target URL, status
  description (including local failure stage), origin, tags/GraphQL, pass-through
  note and selected state. Group rows read host/path level, title, session count,
  expanded/collapsed state and added count.
- The group listening switch is an icon-only toggle (`Shield` when not saved,
  `LockOpen` when saved) with `ListenerState` from saved settings plus the tracked
  running policy (`runtime_ssl_hosts`), fixed 20 px hit area, localized accessible
  label/tooltip, toggled and disabled states. Clicking it never folds the group.
- Status shapes are distinct per semantic state (for example `CircleCheck` for 304,
  `CircleArrowRight` for other 3xx, `ArrowLeftRight` for 101, `Clock` for pending /
  accepted, `LockOpen` for decrypted, `ShieldOff` for pass-through, `ShieldAlert` for
  local CONNECT client-TLS failure, `Unplug` for pass-through dial failure), so color
  is never the only cue.

## 5. Verification and follow-ups

- `cargo test --locked -p qianlier model::status`
- `cargo test --locked -p qianlier-desktop inspector::status`
- `cargo test --locked -p qianlier-desktop ui::tests`
- `cargo build --locked -p qianlier-desktop`

Follow-up ownership:

- #356 (row layout) consumes `Row::status_class`, `Row::content_class`,
  `Row::status_a11y`, `ui::state_glyph`, `ui::state_color`, and §4 budgets.
  Implemented in `desktop/src/inspector/list.rs` (`row`, `row_fit`,
  `target_display`, `assign_target_context`, `ancestors_visible`).
- #357 / tree buckets consume `Row::tunnel_status`, `bucket_status`,
  `failure_stage` and `listener_*` readouts. `desktop/src/inspector/tree.rs`
  stores shared `StatusKind`/`StatusClass` values (no parallel terminal enum),
  derives bucket status with `common_status`, and derives failure stages from
  the shared table. Group rows render the shared state glyph, localized stage
  and accessible description; the group listener toggle uses `listener_*`.
- #358 conflict note: this change does not alter `tree.rs` grouping, folding or
  reveal algorithms. It only reads `depth`, `tree::directories` and group row ids to
  decide path shortening and renders the group row with the new flat layout. #358
  builds on these helpers for tunnel buckets and keyboard/reveal keys; both share
  the same typed `GroupKey` constructors (`ancestors_visible` included).
- Do not add new SVG files or a parallel `AppIcon` enum without revisiting §1.
- Any new native stage must be added to `ConnectionStage::from_proxy`, both hot
  and cold summary mappings, and the status/content tests together.
