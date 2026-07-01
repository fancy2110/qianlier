# Qianlier 功能差距审查与可执行任务

本文已经按当前代码、测试和 `docs/README.md` 中的规范文档重新核验。它是实施任务池，不是架构事实来源；代码和规范文档优先。

## 1. 审查结论

### 1.1 已确认的高优先级缺口

| 缺口 | 结论 | 代码证据 |
|---|---|---|
| VPN 启动是假成功 | 确认 | `Service::connect()` 在 VPN 分支直接发布 `Running`，没有 `NetAgent` |
| PCAP BPF 未应用 | 确认 | `start_capture` 接收 `_filter` 但没有传给 capture；前端发送的参数名是 `filter` |
| PCAP 设备选择链路不完整 | 确认 | 命令在 agent 创建前调用 `set_target_device()`，当前实现只会修改已有 agent |
| PCAP live snaplen 为 200 | 确认 | `CaptureContext::from_source()` 非保存模式使用 `snaplen(200)` |
| 设置与实际代理行为脱节 | 确认，但原文数字已过时 | 当前已映射端口、keepalive、SNI、并发和 body；超时、storage 及策略引擎配置仍未接入 |
| Rewrite/Breakpoint/Map 规则未接入运行时 | 确认 | UI 规则会写入 `DaoSettings`，但与 proxy crate 的规则 DTO 不同，handler 使用空规则或独立文件 |
| droppedCount 永远为 0 | 确认 | 后端有 lag 计数，前端无事件或命令接收计数 |
| Notes 不持久化 | 确认 | Notes 只写入前端 Zustand 内存，后端 record/storage 已有 notes 字段但没有更新命令 |
| 可编辑重放缺失 | 确认 | `replay_request` 只重放原始记录，没有 override DTO |
| 断点缺少完整交互闭环 | 确认 | handler 能暂停/继续，但没有 breakpoint-hit DTO、编辑结果和 Abort 协议 |
| PCAP 详情不是原始协议解析 | 确认 | UI 使用固定节点，Hex 内容由文本再次编码生成，并非 packet bytes |
| Body 搜索、行定位和高亮缺失 | 确认 | `BodyViewer` 只有 Pretty/Raw/Hex 文本输出 |
| WebSocket 只有单帧详情 | 确认 | TrafficRecord 只携带一个 `ws_frame`，没有连接级帧集合 |
| Cache 配置重复 | 确认 | `config.rs` 与 `cache.rs` 各定义一套 `CacheConfig` |

### 1.2 原文中需要纠正的判断

1. “30+ 配置项应全部映射到 `ProxyConfig`”不成立。`ProxyConfig` 只应承载连接、容量、body 和 storage 等基础运行参数；Rewrite、Breakpoint、Map、Throttle、No-Cache 应进入独立的运行时策略配置。
2. Rewrite/Breakpoint/Map 并非“没有持久化”。Settings UI 已通过 `update_settings` 写入 `DaoSettings`；真正缺失的是统一 DTO 和运行时注入。
3. Session 历史恢复已经存在。后端在 `full_persistence=true` 时加载完整记录，Toolbar 会调用 `trafficStore.loadRecords()`；不应再建立“恢复逻辑缺失”任务。
4. metrics、storage、map 等模块不能整体称为死代码。metrics 和 storage 在当前请求链路中被使用，MapEngine 也会加载；问题是策略来源与 Settings 不一致。
5. “全局快捷键”不应默认使用 OS global shortcut。搜索、重放和 Esc 都是应用内命令，应优先使用窗口键盘事件和原生菜单 accelerator，避免抢占系统快捷键。
6. VPN 的 `utun* + pcap` 只是候选技术路线，不是已验证方案。必须先定义 VPN 模式是“观察现有系统隧道”还是“主动捕获隧道流量”。
7. Session 行重新增加 Method/Duration/Size 与当前产品决定冲突。当前 Session 列表明确只展示链接和状态，该任务删除。

### 1.3 暂不进入近期实施的提议

- HTTP/3 MITM：协议、证书、QUIC 降级和客户端兼容范围尚未定义。
- GraphQL Schema 内省：需要目标端授权、认证头处理和明确产品场景，不能视为基础代理缺陷。
- Postman/OpenAPI 导出、流量宏、PAC、统计仪表盘：属于新产品能力，先进入需求评审，不直接开发。
- 独立 Cookies Tab、复杂列排序、Method/Size 范围过滤：与当前精简 Session/Detail 交互方向不一致，暂缓。
- “把所有未调用模块都接入”：禁止按模块存在与否驱动功能，必须先有用户行为和验收契约。

## 2. 任务依赖顺序

```text
FG-01 PCAP 启动契约 ──> FG-10 PCAP 原始字节与协议树

FG-03 基础配置映射 ──> FG-04 策略 DTO 统一 ──> FG-05 策略运行时注入
                                              └─> FG-09 断点交互闭环

FG-03 ──> FG-06 Settings 能力诚实化 ──> FG-08 macOS 系统代理

FG-02 VPN 真实状态、FG-07 丢包遥测、FG-11 Notes 持久化、
FG-12 可编辑重放、FG-13 Body 工具、FG-14 应用快捷键可独立推进。
```

## 3. 可执行任务

### FG-01 P0：修复 PCAP 启动参数链路

**目标**

用户选择的设备和 BPF 表达式必须真正用于 live capture；默认抓取完整 packet，不再截断到 200 字节。

**实施范围**

- 定义 `PcapStartOptions { device, filter, snaplen }`，不要继续依赖 agent 创建前无效的 `set_target_device()`。
- 让 `start_capture` 的 IPC 参数名与 TypeScript 调用保持一致。
- 在打开 capture 后调用 libpcap filter，并将非法表达式返回为用户可见错误。
- live snaplen 默认使用 65535；如将来需要预览限制，使用显式设置而非 `save_file` 隐式分支。
- PcapPanel 使用 store action 启停并呈现 Starting/Running/Failed，禁止直接吞掉 invoke 错误。

**验收**

- 选择非默认设备时实际绑定该设备。
- `tcp port 443` 仅产生匹配 packet；非法 BPF 显示错误且状态回到 Failed/Idle。
- 大于 200 字节的 packet 不被固定截断。

**验证**

```bash
cargo test -p qianlier service::pcap
cargo check --workspace --all-targets
pnpm check
```

**提交边界**：PCAP command、service/capture context、前端 PCAP store/UI 和对应 IPC 文档一次提交。

### FG-02 P0：消除 VPN 模式假 Running

**目标**

在真实 VPN agent 完成前，应用不得报告一个不存在的捕获服务正在运行。

**实施范围**

- 明确产品契约：只读系统 VPN 状态，或主动捕获 `utun*` 流量。
- 契约确定前，`start_vpn` 返回结构化 Unsupported 错误，Toolbar 不显示伪造的固定 `utun6` endpoint。
- 如果选择只读模式，将 VPN 页面定义为监控视图并移除 Start/Stop 语义。
- 如果选择捕获模式，再设计 `VpnAgent`、权限、设备变化和断线重连；不得直接复制 PCAP service 后宣称完成。

**验收**

- 点击 VPN 不会进入无 agent 的 Running。
- UI 文案、状态机和实际能力一致。

**验证**

```bash
cargo test -p qianlier service
pnpm check
pnpm check:layout
```

### FG-03 P0：建立 DaoSettings 到基础运行配置的唯一映射

**目标**

所有已经被 active proxy runtime 支持的基础字段都从一个可测试的转换函数生成，避免 `Service::connect()` 手工漏字段。

**实施范围**

- 新增经过验证的转换层，例如 `ProxyRuntimeConfig::try_from(&DaoSettings)`；不要把 UI DTO 直接放进 proxy crate。
- 首批接入：http/https port、keepalive、SNI、max clients、max streams、proxy/upstream timeout、capture body、body limit、storage enabled/retention/max records。
- 对端口、超时、上限和路径做校验，返回字段级错误。
- 明确设置生效时机：运行中的代理需要提示重启，禁止 UI 显示已生效但 runtime 仍使用旧值。
- `ProxyOptions.storage_enabled` 与 `StorageConfig` 必须使用同一来源。

**验收**

- 每个支持字段都有 mapping unit test。
- 修改超时、body limit、storage 后重启代理，runtime 使用新值。
- 未支持字段不会被静默假装生效。

**验证**

```bash
cargo test -p qianlier settings
cargo test -p qianlier service::proxy
cargo check --workspace --all-targets
```

**依赖**：无。FG-04、FG-06、FG-08 依赖本任务。

### FG-04 P0：统一 Rewrite/Breakpoint/Map 策略 DTO

**目标**

删除 Settings rule 与 proxy engine rule 的双重、不兼容定义，建立 Rust、TypeScript、持久化一致的协议。

**实施范围**

- 为三类规则定义 canonical DTO 和稳定 id；明确 pattern 语义、method、phase、action、target 和 enabled。
- 设计旧 `dao_settings.json` 的兼容读取或显式迁移；不得静默丢规则。
- Rust 与 TypeScript 镜像在同一提交更新。
- Add Rule 必须产生可编辑的完整规则，不能继续插入固定占位值。
- 更新 `docs/ipc-protocol.md` 和持久化规范。

**验收**

- 三类规则均可 round-trip 序列化。
- 前端创建、编辑、删除后重启应用仍一致。
- 旧格式有测试覆盖。

**验证**

```bash
cargo test -p qianlier settings
pnpm check
pnpm build
```

### FG-05 P0：将策略配置注入 active proxy handler

**目标**

Rewrite、Breakpoint、Map、Throttle、No-Cache 的开关和规则由当前应用设置驱动，而不是 handler 内部空默认值或独立 JSON 文件。

**实施范围**

- 为 `ProxyServerBuilder`/`HttpMessageHandlerBuilder` 增加明确的 policy configuration 输入。
- 注入 canonical Rewrite/Breakpoint/Map rules、Throttle profile、No-Cache。
- 明确设置快照语义：第一版允许“重启代理后生效”，不必先做运行时热更新。
- 对每类策略增加 handler 级行为测试。
- 完成后删除 Settings 中对应 TODO。

**验收**

- 每类策略至少一个端到端请求测试证明行为改变。
- 禁用策略时请求行为保持原样。
- handler 不再从与 DaoSettings 无关的位置加载同名规则。

**验证**

```bash
cargo test -p proxy handler
cargo test -p qianlier service::proxy
./scripts/verify_proxy.sh 8080 8443
```

**依赖**：FG-03、FG-04。

### FG-06 P1：让 Settings 只展示真实可用能力

**目标**

设置页不再出现“可保存但不生效”的控件。

**实施范围**

- 建立字段清单：active、restart-required、planned 三种状态。
- 先补齐 FG-03 已支持的 timeout、max streams、body limit、storage retention/max records。
- FG-05 完成后再开放策略编辑器。
- reverse proxy、static file、allow/block list 等未接入 active runtime 的字段先隐藏或明确禁用，不以“控件齐全”作为完成标准。
- 保存失败必须回滚 optimistic state 或显示明确错误。

**验收**

- 每个可编辑字段都能追踪到 active runtime 行为或明确的持久化行为。
- restart-required 有统一提示。
- 不存在无效果的可点击开关。

**验证**

```bash
pnpm check
pnpm build
pnpm check:layout
```

### FG-07 P1：暴露 dropped traffic 遥测

**目标**

前端 droppedCount 反映真实 relay lag，用户能识别记录不完整。

**实施范围**

- 合并 Service agent relay 与 Tauri event relay 的 dropped 计数口径。
- 提供 typed event 或 status snapshot，不通过日志猜测。
- serviceStore 订阅并更新 droppedCount；StatusBar 在大于 0 时显示警告。
- 定义启动、清空和模式切换时的 reset 语义。

**验收**

- 人工制造 channel lag 时计数递增。
- 正常流量下保持 0；重启后的行为符合定义。

**验证**

```bash
cargo test -p qianlier service
pnpm check
```

### FG-08 P1：macOS 系统代理安全生命周期

**目标**

提供可审计的一键系统 HTTP/HTTPS 代理开关，并可靠恢复用户原配置。

**实施范围**

- 先实现只读查询：列出 active network service 和当前 web/secure proxy 状态。
- 启用前保存原配置；只修改用户明确选择的 network service。
- Stop、正常退出和失败回滚恢复原值；异常退出后的恢复策略必须记录。
- 使用薄 Tauri command + service 模块，不从 Svelte 直接执行 shell。
- 权限失败、network service 变化和企业策略限制必须可见。

**验收**

- 开关前后 `networksetup -getwebproxy/-getsecurewebproxy` 与 UI 一致。
- 原本已有代理的用户关闭 Qianlier 后恢复原值，而不是一律关闭。
- 不影响 PAC/SOCKS 等未选择配置。

**验证**

```bash
cargo test -p qianlier system_proxy
cargo check --workspace --all-targets
pnpm check
```

**依赖**：FG-03；这是高影响系统操作，必须单独提交。

### FG-09 P1：断点命中、编辑和决策协议

**目标**

将现有 pause/resume 能力升级为可操作的 Forward、Edit & Forward、Abort 流程。

**实施范围**

- 定义 `breakpoint-hit` payload、唯一 hit id、phase、请求/响应可编辑字段。
- 定义 response command：forward、replace-and-forward、abort；防止旧 hit 或重复响应。
- handler 等待必须有超时和 service stop 取消路径。
- 前端使用工作区内编辑面板或模态，覆盖 loading、validation、disconnect 状态。

**验收**

- Request 和 Response phase 都有集成测试。
- Abort 不会泄漏半开连接；Stop 不会永久挂起等待者。
- 快速连续命中不会串改 session。

**验证**

```bash
cargo test -p proxy breakpoint
cargo test -p qianlier breakpoint
pnpm check
pnpm build
```

**依赖**：FG-04、FG-05。

### FG-10 P1：PCAP 原始字节与协议详情

**目标**

Hex 和协议树基于真实 packet bytes，而不是把展示文本再次编码。

**实施范围**

- 扩展 PCAP DTO，携带受上限保护的原始 bytes 和解析层列表。
- 第一阶段支持 Ethernet、IPv4/IPv6、TCP、UDP、ICMP；DNS/TLS/HTTP 作为后续解析器。
- 前端协议树由层 DTO 渲染，Hex selection 与字段 offset 联动。
- 对截断、未知协议和 malformed packet 提供安全 fallback。

**验收**

- fixture packet 的 Hex 与原文件字节一致。
- 已知 fixture 的层级、地址、端口和长度解析正确。
- 大 packet 不造成无界 IPC payload。

**验证**

```bash
cargo test -p qianlier pcap
pnpm check
pnpm check:layout
```

**依赖**：FG-01。

### FG-11 P2：Notes 后端持久化

**目标**

Session notes 在刷新和重启后保留。

**实施范围**

- 新增 typed command 更新指定 traffic record 的 metadata.notes。
- 更新内存 TrafficStore，并在 full persistence/SQLite 所有者中保持一致。
- 前端 NotesTab 通过 store action 保存，等待后端成功后再显示 Saved。
- 处理不存在 id、只读历史记录和保存失败。

**验收**

- 保存、reload、应用重启后 notes 一致。
- 保存失败不会显示成功。

**验证**

```bash
cargo test -p qianlier traffic_notes
pnpm check
```

### FG-12 P2：可编辑请求重放

**目标**

用户可修改 method、URL、headers 和 body 后重发，并将结果记录为新 session。

**实施范围**

- 定义 `ReplayRequestInput`，包含 source id 和可选 overrides。
- 后端校验 URL、header name/value、body encoding 和 size limit。
- 明确敏感 header 默认行为；不要静默复制失效的 Content-Length。
- 前端编辑器复用 Request General/Headers/Body 的结构。

**验收**

- 原样 Replay 与 Edit & Replay 均有集成测试。
- 修改后的请求和响应作为新记录出现，并保留 source id 追踪信息。

**验证**

```bash
cargo test -p qianlier replay
pnpm check
pnpm build
```

### FG-13 P2：Body Viewer 检索与可读性

**目标**

在不破坏大 body 性能和 binary/image 展示的前提下提供搜索、匹配计数、行号和 JSON/XML/HTML 基础高亮。

**实施范围**

- 先实现文本搜索、next/previous、匹配计数和行号虚拟化策略。
- 高亮只对可识别文本 MIME 和大小阈值内内容启用。
- Binary/Image 继续使用现有 Hex/Preview；truncated 状态保持可见。
- 优先使用轻量 tokenizer；引入依赖前提交 bundle size 和许可证评估。

**验收**

- JSON、XML、text、binary、image fixture 均不回归。
- 大 body 不阻塞主线程，搜索可取消或限制。

**验证**

```bash
pnpm check
pnpm build
pnpm check:layout
./scripts/verify_proxy.sh 8080 8443
```

### FG-14 P2：应用内键盘命令层

**目标**

提供窗口内快捷操作，不抢占操作系统级全局快捷键。

**实施范围**

- Command/Ctrl+F 聚焦 session filter，Esc 关闭菜单/模态或返回列表。
- Replay、Clear 等危险或有副作用动作使用原生菜单 accelerator，并遵循当前 selection。
- 输入框、textarea 和系统菜单焦点下不得误触命令。
- 只有确有后台触发需求时才使用 global-shortcut plugin。

**验收**

- macOS Command 与其他平台 Ctrl 行为一致。
- 焦点和禁用状态有自动化覆盖。

**验证**

```bash
pnpm check
pnpm build
```

### FG-15 P2：收敛 active proxy runtime 与重复模块

**目标**

消除“模块存在即功能完成”的误导，建立唯一运行入口，并逐步移除 crate 级 `#![allow(dead_code)]`。

**实施范围**

- 记录当前真实调用链：`Service -> ProxyService -> ProxyRuntime -> ProxyServer -> HttpMessageHandler`。
- 审查 `ProxyEngine`、pipeline registry、query/repeat/waterfall、H3、reverse proxy、cache 的真实 caller 和测试。
- 对每个模块做三选一：接入有验收的产品路径、保留为明确实验 feature、或删除。
- 合并重复 `CacheConfig`；禁止两套同名配置继续演进。
- 分模块移除 dead-code allow，不做一次性大爆炸重构。

**验收**

- architecture 文档只描述实际 active runtime。
- 未启用实验能力由 Cargo feature 隔离，不出现在 Settings 中。
- `cargo clippy --lib -p proxy` 不依赖 crate 级 blanket dead-code suppression。

**验证**

```bash
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --lib -p proxy
cargo fmt --all -- --check
```

## 4. 推荐执行批次

1. **Correctness 批次**：FG-01、FG-02、FG-03、FG-07。
2. **Policy 批次**：FG-04、FG-05、FG-06。
3. **Core interaction 批次**：FG-08、FG-09、FG-10、FG-11、FG-12。
4. **Inspector quality 批次**：FG-13、FG-14。
5. **Architecture cleanup 批次**：FG-15，在行为测试稳定后逐模块推进。

每个 FG 任务独立提交。跨 Rust/TypeScript IPC 的任务必须在同一提交同步 DTO、命令注册、错误处理、测试和 `docs/ipc-protocol.md`；代理运行时行为变化同时更新对应规范文档。
