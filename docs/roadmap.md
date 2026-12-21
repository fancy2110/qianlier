# Qianlier 执行计划（Roadmap）

> 本文保留历史任务和验收记录。Tauri 与 Svelte 的完成标记仅适用于旧宿主。
> 核对当前实现时，以代码、测试和[原生架构](architecture.md)为准，按[验证流程](verification-workflow.md)重新验收。

## 1. 项目定位

Qianlier（千里耳）是 **macOS 优先的 GPUI Kit 流量检查工具**，有两个主模式和一项辅助诊断功能。

1. **HTTP/HTTPS MITM 代理**（`crates/proxy`，核心）——本机代理抓包。
2. **Capture 数据包捕获**——链路层/网络层观测（libpcap）。
3. **VPN 状态监控**——只读观测系统隧道（不主动捕获）。

差异化方向（已在代码中成形）：

- **远程设备隧道抓包**：手机（Android/iOS）通过 Noise 加密隧道把流量回传到
  桌面网关做统一 MITM/检查（`crates/tunnel-core` + `crates/tunnel-gateway`
  + `crates/tauri-plugin-tunnel`）。这是相对 Charles/Proxman 的关键差异点。

一句话目标：**做一个本地优先、可远程抓手机流量、可拦截改写的现代抓包调试台。**

## 2. 业界网络调试工具的常见诉求（对照）

| 诉求 | 代表工具 | Qianlier 现状 |
|---|---|---|
| HTTP/HTTPS 抓包 + 解密 | 全部 | ✅ 引擎完备（MITM、CA、SNI） |
| 请求/响应详情（headers/body/timing） | 全部 | ✅ 已具备 |
| 过滤 / 搜索 / 分组 | Charles、Proxman | ✅ 列表过滤 + 树分组 |
| **请求拦截改写（断点 Breakpoint）** | Charles、Proxman、mitmproxy | ⚠️ 引擎有，UI 决策闭环待打磨 |
| **Map Local / Map Remote（静态映射）** | Charles、Whistle | ⚠️ 引擎有 `map.rs`，规则链路已接通 |
| **Rewrite（URL/Header/Body 改写）** | Charles、Whistle | ✅ 规则已注入运行时 |
| **弱网模拟（throttle）** | Charles、Proxman | ⚠️ 引擎有 + 设置已注入，UI 待暴露 |
| **DNS 欺骗 / 指定 IP** | Whistle、Proxman | ⚠️ 引擎有 `dns_spoof.rs`，未暴露 IPC/UI |
| **No-Cache / 禁缓存** | Charles | ✅ 设置已注入 |
| **可编辑重放（Repeater/Compose）** | Proxman、Burp、mitmproxy | ✅ 后端 `replay_request` 支持 override |
| **HAR 导出 / 导入** | 全部 | ⚠️ 前端单条导出；引擎有 `har.rs`，缺批量/导入 |
| **cURL 复制** | Proxman、mitmproxy | ✅ 已有 |
| **WebSocket 帧检查** | Proxman、Charles | ⚠️ 仅单帧 `ws_frame`，缺连接级帧流 |
| **HTTP/3 / QUIC** | Proxman（实验） | ❌ 引擎有 `h3_server.rs` 雏形，未产品化 |
| **手机/远程设备抓包** | Proxman（设备代理） | 🌱 隧道框架已就绪，移动端闭环是差异点 |
| **脚本/规则扩展** | Whistle（规则）、mitmproxy（Python） | ❌ 未规划，见 §6「明确不做」 |
| **会话持久化 / 历史** | 全部 | ✅ 全量持久化 + 原生数据目录 |
| **系统代理一键开关** | Charles、Proxman | ✅ 已有（含安全恢复） |
| **证书信任引导** | 全部 | ✅ 有 `copy_cert_to_downloads`，引导可加强 |

图例：✅ 已接通可用 ｜ ⚠️ 引擎/后端有但未完全产品化 ｜ 🌱 框架就绪待闭环 ｜ ❌ 未做

## 3. 现状核验结论（2026-09 核验）

历史任务池 `.trae/documents/feature-gap-analysis.md`（FG-01～FG-15）经代码核验，
**大部分 P0/P1 已完成**：

- ✅ FG-01 Capture 启动链路（`CaptureStartOptions`、snaplen、BPF）— 见 `service/capture.rs`
- ✅ FG-02 VPN 假 Running — 已改为返回 unsupported（有测试）
- ✅ FG-03/04/05 配置映射 + 策略 DTO + 运行时注入 — `service/proxy.rs` 注入 rewrite/breakpoint/map/throttle/no_cache
- ✅ FG-07 dropped 遥测 — `dropped_traffic_telemetry`
- ✅ FG-09 断点 — 引擎 `BreakpointHit` + IPC `breakpoint_respond` + `BreakpointDialog.svelte`
- ✅ FG-10 Capture 协议树 — `ProtocolLayer`/`PacketField`
- ✅ FG-11 Notes 持久化 — `update_traffic_notes`
- ✅ FG-12 可编辑重放 — `replay_request` + override DTO（有测试）
- ✅ FG-08 系统代理安全生命周期 — `service/system_proxy/`
- ⚠️ FG-06 Settings 诚实化 — 已在 `docs/settings-capabilities.md` 标注不生效字段，**但 UI 仍展示**
- ⚠️ FG-13 Body 工具 — 无搜索/行定位/高亮
- ⚠️ FG-14 应用快捷键 — 仅部分（ContextMenu/appCommands）
- ⚠️ FG-15 重复 `CacheConfig` — 仍在 `config.rs` 与 `cache.rs` 各一份

**结论**：下一阶段的主线不是「补基础功能」，而是 **把已就绪的引擎能力产品化 +
打通移动端远程抓包闭环**。

## 4. 执行批次

按「用户价值 × 依赖关系 × 单人可交付」排序。每个任务给出：目标、范围、验收、
最快验证、预估。标签：`P0` 近期 / `P1` 紧随 / `P2` 之后。

---

### 批次 A：诚实化与打磨（让现有功能真正好用）P0

#### A1. Settings 能力诚实化（FG-06 收尾）
- **目标**：UI 不展示不生效的设置；已生效的 throttle 暴露出来。
- **现状证据**：`docs/settings-capabilities.md` 列出 `reverse_proxy_enabled`、
  `upstream_servers`、`load_balance_strategy`、`routing_rules`、health-check、
  static-file-server、`default_internet_proxy_enabled`、URL/host allow/block list
  等字段**无活动代理路径消费**，但 `SettingsPage.svelte` 仍渲染。
- **范围**：
  - 从 SettingsPage 移除/折叠不生效字段（或加「实验性/未启用」标记并禁用）。
  - 把 `throttle_enabled` + `throttle_profile`（已注入运行时）做成可见的弱网下拉。
  - 更新 `docs/settings-capabilities.md` 与 UI 保持一致。
- **验收**：界面上每个可操作设置都有对应运行时消费；`pnpm check:layout` 通过。
- **验证**：`pnpm check` + `pnpm test`；人工核对 settings-capabilities 矩阵。
- **预估**：0.5 天。

#### A2. 弱网模拟（throttle）产品化
- **目标**：用户可一键选择「3G/弱网/高延迟」等 profile 并即时生效。
- **现状证据**：引擎 `crates/proxy/src/throttle.rs` 已被 handler 调用；
  `service/proxy.rs:158` 已注入 `throttle_enabled/profile`；`THROTTLE_PROFILES`
  有校验。缺前端控制。
- **范围**：Toolbar/StatusBar 加快网入口；复用 `update_settings`；运行中切换需
  确认是否热生效（若需重启代理，给出提示）。
- **验收**：选弱网后，经代理的请求 RTT/吞吐明显变化；关闭后恢复。
- **验证**：`./scripts/verify_proxy.sh`（app 运行时）对比开关前后耗时。
- **预估**：1 天。

#### A3. Body 查看器检索与可读性（FG-13）
- **目标**：Body 面板支持关键字搜索、匹配计数、行号、JSON/文本高亮定位。
- **现状证据**：`BodyViewer` 当前仅 Pretty/Raw/Hex 文本输出，无搜索态。
- **范围**：纯前端 `src/lib/components/proxy/detail/` + store action；不碰 IPC。
- **验收**：长 body 可搜索、跳转、高亮；vitest 覆盖搜索/高亮纯函数。
- **验证**：`pnpm test`（新增纯函数测试）+ `pnpm check:layout`。
- **预估**：1 天。

#### A4. WebSocket 连接级帧流（模型/UI 已完成；数据面接线待真机）
- **目标**：选中一条 WS 连接，看到该连接上的完整双向帧序列（方向/类型/时间/载荷）。
- **现状证据**：`TrafficRecord` 新增有序 `ws_frames` 帧流（`record.rs`），
  `WsConnectionTracker` 按连接聚合为一条记录（`tunnel.rs`，含单元测试），
  前端 `WsTab.svelte` 渲染连接级帧时间线。**未完成**：`mitm_relay` 目前用
  hyper 解析 HTTP，未接管 101 升级后的双向字节流，因此 tracker 尚未挂到
  生产数据面（原 `sniff_ws_frames` 也仅测试调用）。
- **剩余范围**：在 101 升级路径拦截双向 IO 流，逐块 `tracker.observe` 并在连接
  结束时 `finish`；定义帧缓冲上限。需要真实 WS 客户端/服务器验证，不能离线回放。
- **验收（真机）**：WS 握手后多条消息按序展示，含方向与文本/二进制标记。
- **预估（剩余）**：1.5 天（需真机调试）。

---

### 批次 B：把引擎能力接出来（高价值、低成本）P1

#### B1. DNS 欺骗 / 指定上游 IP（dns_spoof）— ✅ 已完成
- **结果**：规则 DTO 已走 `DaoSettings.dns_spoof_rules` 持久化，经
  `ProxyPolicyConfig` 注入 handler 连接上游时生效；Settings &rarr; DNS 提供
  规则编辑（名称/host 模式/目标 IP/启用）。详见 `docs/settings-capabilities.md`。
- **剩余验证**：真机 `verify_proxy.sh` 断言 `example.com → 127.0.0.1` 命中。

#### B2. HAR 批量导出与导入 — ✅ 已完成
- **结果**：新增 `export_traffic_har`（支持 ids 白名单、跳过非 HTTP 记录）与
  `import_traffic_har`（解析并追加进 store，返回导入数），Toolbar 提供导出/导入入口，
  后端用引擎 `har.rs` 标准实现。
- **剩余验证**：人工用 Charles/Proxyman/浏览器打开导出文件确认兼容。

#### B3. 断点交互闭环（FG-09）— ✅ 已完成
- **结果**：请求侧（`handler.rs` 替换/Abort）与响应侧均消费 `BreakpointDecision`；
  `BreakpointDialog.svelte` 提供 Abort / Forward / Edit & Forward，可编辑
  method/url/status/headers/body；超时与重复/陈旧 id 均安全回退 Abort。

#### B4. 收敛重复 CacheConfig（FG-15）— ✅ 已完成
- **结果**：磁盘缓存 feature 编译已损坏且无工作区成员启用，已删除该 opt-in
  feature、`config.rs` 里重复的磁盘 `CacheConfig`/builder/常量及未引用的
  `infra` 模块；保留正在使用的内存缓存并统一为单一实现，工作区编译/clippy 全绿。

---

### 批次 C：移动端远程抓包闭环（差异化主线）P1

> 现状：隧道框架（Noise 握手、frame、half-close、协议检测、TCP connect、
> 配对/持久化/防爆破）**桌面侧基本就绪**；Android 插件能起 VPN 并回传；
> 缺「设备流量真正进桌面 MITM 并在列表里归因到设备」的完整验收与 iOS。

#### C1. 远程设备流量端到端打通与验收
- **目标**：Android 设备经隧道访问 HTTP/HTTPS，桌面列表出现带设备名归因的记录。
- **现状证据**：`tunnel-http-200`、`tunnel-tls-passthrough` 两个 fixture 目前
  在 trafficgen 里 **SKIP**（需真机/真隧道）；`MetadataRecord` 已有
  `device_id/device_name/tunnel_type`。
- **范围**：
  - 打通 `ingress.rs → proxy tunnel 入口 → MITM → record(设备归因)`。
  - 把两个 SKIP 场景变成可在设备上跑的验收脚本（扩展 `verify_tunnel.sh` /
    `verify_android_tunnel.sh`）。
  - 证书：设备需信任桌面 MITM CA（给出安装引导）。
- **验收**：手机浏览器访问站点，桌面实时显示该设备名 + 解密内容。
- **验证**：真机/模拟器 + `./scripts/verify_android_tunnel.sh`；离线 fixture 保持。
- **预估**：3–5 天（含真机调试，不确定性最高）。

#### C2. 配对与设备管理体验 — 二维码已完成（设备状态/真机待 C1）
- **结果**：配对区现显示二维码（编码 LAN host + port + code，纯前端 `qrcode` 生成），
  同时保留手动码/端点输入；扫码无需手填 IP。
- **剩余（依赖 C1 真机）**：设备列表在线状态/流量/流数展示的真机联调。

#### C3. iOS 隧道插件评估（P2）— ✅ 调研完成
- **结果**：见 `docs/ios-tunnel-feasibility.md`。结论：iOS 无 Android `VpnService`
  式的低门槛全设备抓包；`NEPacketTunnelProvider` 等需付费账号 + Apple 逐项审批的
  Network Extension entitlement，模拟器不支持 NE。推荐先做 Phase 0（系统代理 +
  CA 信任引导，零 entitlement），拿到授权后再做 PacketTunnelProvider；桌面侧无需改动。

---

### 批次 D：工程与发布 P2

#### D1. 首次发布打包与签名 — 配置/CI 已完成（真实签名待证书）
- **结果**：`bundle.macOS`（最低 10.15、hardened runtime entitlements、Info.plist、
  DMG 布局）、tag 触发的 `.github/workflows/release.yml`（有 Apple secrets 时
  tauri-action 签名+公证+发 Release，缺 secrets 时产出未签名 draft DMG）。
  详见 `docs/release.md`。
- **剩余**：配置 6 个 Apple secrets 并在干净机器实测安装；需要付费开发者证书。

#### D2. 证书信任引导 — ✅ 已完成
- **结果**：新增 `install_ca_trust`（macOS `security add-trusted-cert` 入 System
  keychain，管理员授权；CA 未生成/非 macOS 有明确回退指引），Settings CA 区新增
  「Trust in Keychain」按钮，保留下载与既有安装引导。

#### D3. 应用内快捷键层（FG-14 收尾）— ✅ 已完成
- **结果**：File/Capture/View 原生菜单此前只有静态 `.text()`（无 accelerator、
  不响应）。现补齐 accelerator 并转发前端：⌘F 搜索、⌘K 清搜索、⌘L 清会话、⌘S 导
  HAR、⌘T 切树/列表、⌘R 重放、⌘Enter/⌘. 启停、⌘1/⌘2 切 Proxy/Capture；另有
  ⌘E 切换捕获、⌘⇧L 切换主题（前端键盘桥；⌘⇧L 先于 ⌘L 匹配，避免误清会话）。
  Help &rarr; Certificate Guide 跳转 Settings &rarr; HTTPS/CA；Help &rarr;
  Open Logs 打开文件日志目录（本版本新增的 `~/Library/Logs/qianlier`）。
  File &rarr; Import PCAP 因没有对应导入命令不随版本发布，等命令落地后再加回。

### 批次 E：长时运行内存治理（P0，目标稳态 ≤ 512MB / 硬顶 1GB）— 核心已完成
规范见 `docs/memory-budget.md`。
- ✅ **E1 会话存储字节预算**：`TrafficStore` 从只按 5000 条数裁剪改为条数 +
  256MiB 保留字节双上限，滚动计数、尾部淘汰，单条超大记录仍保留最新一条。
- ✅ **E2 body 上限下调**：录制上限 10MiB→2MiB（常量 + DaoSettings 默认）。
- ✅ **E3 热路径无意义持久化**：storage 关闭时不再建内存 SQLite、不再每条记录
  做 JSON 序列化 + INSERT，`TrafficStorage` 无连接并短路全部读写。
- ✅ **E4 转发缓冲封顶**：请求/响应体超过 16MiB 时改流式透传、不整包 `collect()`，
  超大响应通过 `ResponseRecord.body_omitted` 在 UI 说明，转发不中断。
- ✅ **E5 前端窗口裁剪**：前端列表只保留无 body 摘要，防御性 5000 行上限，详情
  仍按需 `get_traffic_detail`。
- ✅ **E6（冷热分层 + body spill）**：超过热窗口的旧记录在内存只留无 body 摘要，完整
  数据外溢 `body_spill.db`（50k 行 / 7 天保留），详情按需单行读回；由
  `body_spill_enabled`（默认开）控制。剩余：`full_persistence` 改增量/防抖落盘（当前
  每条 insert 仍全量重写 JSON）。

---

## 5. 建议推进顺序

```
A1 (Settings 诚实化) ──> A2 (弱网 UI)
        │
        └──> A3 (Body 搜索) ──> A4 (WS 帧流)
                                  │
B4 (CacheConfig 收敛, 可随时插)   │
        │                         │
        ├──> B1 (DNS 欺骗) ──> B2 (HAR) ──> B3 (断点打磨)
        │
        └──> C1 (远程隧道 E2E) ──> C2 (配对体验)
                                  │
D2 (证书引导, 与 C1 强相关)        │
                                  └──> D1 (打包发布) ──> C3 (iOS 调研)
```

**近期 1–2 周建议**：先做 **A1→A2→A3→B4**（都是低风险、立竿见影、纯本地可验证），
让单机体验闭环；同时安排 **C1 的真机验收**（差异点、不确定性最高，越早踩坑越好）。

## 6. 明确暂不做（避免精力分散）

依据 `feature-gap-analysis.md` §1.3 与当前定位，以下**不进入近期开发**：

- **HTTP/3 / QUIC MITM**：协议、证书、QUIC 降级、客户端兼容面未定义（`h3_server.rs` 仅雏形）。
- **脚本/插件扩展系统**（类 mitmproxy Python、Whistle 规则语言）：先用内置规则能力覆盖。
- **Postman/OpenAPI 导出、流量宏、PAC、统计仪表盘**：属新产品形态，先评审。
- **独立 Cookies Tab、复杂多列排序、Method/Size 范围过滤**：与精简 Session/Detail 交互方向冲突。
- **VPN 主动捕获**：VPN 模式定位为只读系统隧道监控；`utun + libpcap` 是未定技术路线。
- **GraphQL Schema 内省**：需授权/认证头/明确场景，非基础代理缺陷。

> 规则：禁止「因为引擎里有模块就接出来」。每个能力产品化前，先写用户行为与验收契约。

## 7. 每个任务的通用交付标准（DoD）

沿用 `docs/workflow-solo.md`：

1. 代码和测试同一次提交。原生宿主核对冻结的 DTO 快照，只有维护实时 IPC 的宿主才重新生成绑定。
2. 更新对应规范文档（`docs/README.md` 索引）+ `CHANGELOG.md` Unreleased。
3. 确定性流量场景加到 `crates/proxy/src/fixtures.rs`，`verify_fixtures.sh --write` 同步。
4. pre-push 运行离线检查，CI 另跑锁定依赖审计。真实代理和设备验证需在获准环境单独运行。
5. 一件事一个 Conventional Commit，直接落 `main`，不堆 WIP。
