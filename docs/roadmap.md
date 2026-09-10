# Qianlier 执行计划（Roadmap）

> 本文是基于当前代码、测试、规范文档核验后的**可执行路线图**，不是愿景清单。
> 事实优先级：当前代码/测试 > 规范文档 > 本文。每个任务都标注了「现状证据」，
> 开工前先按任务路由表（`AGENTS.md`）跑最小验证，避免在已完成的事上重复投入。

## 1. 项目定位

Qianlier（千里耳）是 **macOS 优先的 Tauri 2 流量检查工具**，三条数据面：

1. **HTTP/HTTPS MITM 代理**（`crates/proxy`，核心）——本机代理抓包。
2. **PCAP 实时抓包**——链路层/网络层观测。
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

- ✅ FG-01 PCAP 启动链路（`PcapStartOptions`、snaplen、BPF）— 见 `service/pcap.rs`
- ✅ FG-02 VPN 假 Running — 已改为返回 unsupported（有测试）
- ✅ FG-03/04/05 配置映射 + 策略 DTO + 运行时注入 — `service/proxy.rs` 注入 rewrite/breakpoint/map/throttle/no_cache
- ✅ FG-07 dropped 遥测 — `dropped_traffic_telemetry`
- ✅ FG-09 断点 — 引擎 `BreakpointHit` + IPC `breakpoint_respond` + `BreakpointDialog.svelte`
- ✅ FG-10 PCAP 协议树 — `ProtocolLayer`/`PacketField`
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

#### B1. DNS 欺骗 / 指定上游 IP（dns_spoof）
- **目标**：像 Whistle 一样把某 host 指到指定 IP，用于测试环境切换。
- **现状证据**：引擎 `crates/proxy/src/dns_spoof.rs` 已存在且被内部引用，
  但**无 IPC 命令、无 UI**。
- **范围**：
  - 定义规则 DTO（host → ip，启用开关），走 settings 持久化 + 运行时注入
    （参照 rewrite/map 的既有模式）。
  - `ts-rs` 生成绑定；前端规则编辑（可先做简单列表）。
- **验收**：配置 `example.com → 127.0.0.1` 后，经代理请求命中指定 IP。
- **验证**：proxy 集成测试 + `verify_proxy.sh`；`verify_ts_bindings.sh`。
- **预估**：1.5 天。

#### B2. HAR 批量导出与导入
- **目标**：导出整个会话为标准 HAR；支持导入 HAR 回放/查看。
- **现状证据**：前端仅单条导出（`ContextMenu.svelte:84` 手写 HAR）；
  引擎有 `har.rs`。
- **范围**：后端用引擎 `har.rs` 做批量导出命令 + 导入解析为只读记录；
  替换前端单条手写为后端标准实现（保证字段一致）。
- **验收**：导出的 HAR 能被 Charles/Proxman/浏览器打开；导入后详情可见。
- **验证**：proxy 单测（HAR round-trip）+ 人工用第三方工具打开。
- **预估**：1.5 天。

#### B3. 断点交互闭环打磨（FG-09 收尾）
- **目标**：断点命中后可修改请求/响应并 Continue，或 Abort；体验对齐 Proxman。
- **现状证据**：后端 `breakpoint_respond` + `BreakpointDialog.svelte` 已有；
  需核验编辑结果是否完整回传、Abort 协议、超时行为。
- **范围**：先补端到端测试（命中→编辑→放行→上游收到改写）；再补 UI 缺口。
- **验收**：改 header/body 后上游实际收到改写值；Abort 返回客户端错误。
- **验证**：proxy 集成测试（断点命中/编辑/中止三态）。
- **预估**：1.5 天。

#### B4. 收敛重复 CacheConfig（FG-15）
- **目标**：删除 `config.rs` 与 `cache.rs` 的重复定义，单一事实源。
- **现状证据**：两处 `struct CacheConfig`。
- **范围**：纯重构 + 调用点统一；无行为变化。
- **验收**：`cargo test -p proxy` 全绿，clippy 无重复定义警告。
- **预估**：0.5 天。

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

#### C2. 配对与设备管理体验
- **目标**：桌面显示二维码/配对码，手机扫码完成配对与证书安装。
- **现状证据**：配对码流程已有（`start_tunnel_pairing`/`confirm_tunnel_pairing`），
  设备持久化已修复；`DeviceConnectionDialog.svelte` 已有基础 UI。
- **范围**：二维码承载网关地址+配对码；设备列表显示在线状态/流量/流数（DTO 已生成）。
- **验收**：新设备从扫码到出流量 < 1 分钟，无需手动填 IP。
- **预估**：2 天（依赖 C1）。

#### C3. iOS 隧道插件评估（P2，先调研）
- **目标**：评估 iOS Network Extension / PacketTunnelProvider 的可行性与签名约束。
- **范围**：仅调研 + 文档结论，不写实现（iOS 需要开发者账号与特殊能力）。
- **预估**：1 天调研，产出 `docs/` 结论。

---

### 批次 D：工程与发布 P2

#### D1. 首次发布打包与签名
- **目标**：产出可分发的 macOS `.app`/`.dmg`（签名 + 公证），配 GitHub Release。
- **范围**：Tauri bundle 配置、entitlements（系统代理/网络扩展）、CI 产物上传。
- **验收**：干净机器上可安装运行，代理/抓包/系统代理开关可用。
- **预估**：2–3 天（含苹果证书/公证踩坑）。

#### D2. 证书信任引导
- **目标**：首次启用 HTTPS 解密时，引导用户把 Qianlier CA 加入钥匙串并信任。
- **现状**：`copy_cert_to_downloads` 已有；缺「打开钥匙串/一键安装」引导。
- **预估**：1 天。

#### D3. 应用内快捷键层（FG-14 收尾）
- **目标**：搜索聚焦、清除、重放、切换模式等用窗口级快捷键 + 菜单 accelerator。
- **现状**：仅 ContextMenu/appCommands 部分。
- **预估**：1 天。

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
- **VPN 主动捕获**：VPN 模式定位为只读系统隧道监控；`utun + pcap` 是未定技术路线。
- **GraphQL Schema 内省**：需授权/认证头/明确场景，非基础代理缺陷。

> 规则：禁止「因为引擎里有模块就接出来」。每个能力产品化前，先写用户行为与验收契约。

## 7. 每个任务的通用交付标准（DoD）

沿用 `docs/workflow-solo.md`：

1. 代码 + 测试 + `ts-rs` 绑定（涉及 DTO 时）同一次提交。
2. 更新对应规范文档（`docs/README.md` 索引）+ `CHANGELOG.md` Unreleased。
3. 确定性流量场景加到 `crates/proxy/src/fixtures.rs`，`verify_fixtures.sh --write` 同步。
4. 闸门全绿（pre-push 自动跑）；涉及代理运行时再加 `verify_proxy.sh`/真机脚本。
5. 一件事一个 Conventional Commit，直接落 `main`，不堆 WIP。
