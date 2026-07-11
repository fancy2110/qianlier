# Tunnel Gateway — 详细落地执行计划

> 基于 `tunnel-gateway-implementation-plan.md` 审查结论改写。
>
> 本计划对每项任务给出具体文件路径、API 签名、依赖关系与验证命令，确保 AI agent 可直接执行。

---

## 前置：代码库实际状态清点

| 文件 | 状态 | 核心职责 |
|------|------|---------|
| `crates/tunnel-core/src/types.rs` | ✅ 已实现 | `DeviceId`, `ConnectionTarget`, `StreamType`, `DevicePlatform`, `TunnelType` |
| `crates/tunnel-core/src/framing.rs` | ✅ 已实现 | `FrameHeader`/`StreamFrame` encode/decode, `StreamOpen`, `StreamFlags(SYN/DATA/FIN/RST)` |
| `crates/tunnel-core/src/session.rs` | ✅ 已实现 | `TunnelSession`, `SessionId`, `ReconnectToken` |
| `crates/tunnel-core/src/crypto.rs` | ✅ 已实现 | Noise handshake 框架 |
| `crates/tunnel-gateway/src/acceptor.rs` | ✅ 已实现 | `TunnelAcceptor::serve()` — TLS 监听 + 设备 claim + frame loop |
| `crates/tunnel-gateway/src/session_manager.rs` | ✅ 已实现 | `authorize_device`, `revoke_device`, `register/remove` session, JSON 持久化 |
| `crates/tunnel-gateway/src/ingress.rs` | ✅ 已实现 | `TransparentIngress` — TCP/UDP/DNS 分发, `StreamRegistry` half-close, `detect_protocol` |
| `crates/tunnel-gateway/src/dns_proxy.rs` | ✅ 已实现 | `DnsProxy` UDP 转发, `DnsCache` (P1) |
| `crates/tunnel-gateway/src/socks5.rs` | ✅ 已实现 | SOCKS5 解析器 |
| `crates/proxy/src/tunnel.rs` | ✅ 已实现 | `handle_connect_tunnel()` — CONNECT tunnel TLS MITM 入口 |
| `crates/proxy/src/record.rs` | ✅ 已实现 | `MetadataRecord` 已有 `device_id`, `connection_id`, `tunnel_type`, `TrafficSource::Tunnel` |
| `crates/proxy/src/server.rs` | ✅ 已实现 | `ProxyServer::start()` + TLS |
| `src-tauri/src/commands/tunnel.rs` | ✅ 已实现 | `get_tunnel_gateway_status`, `revoke_tunnel_device` |
| `src-tauri/src/service/tunnel.rs` | ✅ 已实现 | `TunnelService` — 启动/停止 + traffic relay |

> **关键发现**：Phase 2 的大部分数据面功能（frame 处理、half-close、协议检测、TCP connect）**已在 `ingress.rs` 中实现**。执行计划根据此事实调整任务状态。

---

<!-- progress: phase1 → 1.1 ✅ 1.2 ✅ 1.3 ✅ 1.4 pending -->

## Phase 1: 产品化桌面网关（估算 3 个 issue）

**目标**：让桌面网关受用户控制、可观测、在 LAN 上安全暴露。

**前置依赖**：无（基础组件已就绪）。

### Issue 1.1 — 网关生命周期控制 ✅ DONE

**[!] 修改 `src-tauri/src/service/tunnel.rs`**

当前 `TunnelService` 无条件启动。需改为受命令控制的显式生命周期。

```rust
// 新增状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum TunnelGatewayState {
    Idle,
    Starting,
    Listening,
    Pairing,
    Connected,
    Stopping,
    Failed,
}

// 新增方法签名
impl TunnelService {
    /// 改变状态并发射 Tauri 事件
    fn set_state(&self, state: TunnelGatewayState);

    /// 返回当前状态（不含设备列表，那是 command 层的事）
    pub fn state(&self) -> TunnelGatewayState;
}
```

**验证**：
```bash
cargo test -p tunnel-gateway session_manager
cargo check -p Qianlier  # 确认不会无条件启动
```

### Issue 1.2 — 绑定策略与端口验证 ✅ DONE

**[!] 修改 `src-tauri/src/service/tunnel.rs`**

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BindPolicy {
    /// "127.0.0.1" (local-only) 或 "0.0.0.0" (LAN)
    pub host: String,
    pub port: u16,
}

impl BindPolicy {
    /// 验证端口可用
    pub fn validate(&self) -> anyhow::Result<()>;
}
```

`TunnelConfig::bind_addr` 从 `BindPolicy` 构造。端口冲突时返回 `Failed("端口 X 已被占用")`。

### Issue 1.3 — 配对会话模型 ✅ DONE

**[!] 修改 `crates/tunnel-gateway/src/session_manager.rs`**

```rust
// 新增配对会话
pub struct PairingSession {
    pub code: String,         // 6 位一次性验证码
    pub expires_at: Instant,  // 过期时间（例如 120s）
    pub device_name: Option<String>,
}

impl SessionManager {
    /// 生成配对会话，返回验证码
    pub fn start_pairing(&self) -> PairingSession;

    /// 客户端提交验证码 + device_id + device_name → 授权
    pub fn confirm_pairing(
        &self,
        code: &str,
        device_id: DeviceId,
        device_name: String,
        public_key_hex: String,
    ) -> anyhow::Result<DeviceInfo>;

    /// 列出当前活跃配对会话
    pub fn active_pairings(&self) -> Vec<PairingSession>;
}
```

**移除** `src-tauri/src/service/tunnel.rs` 中的 `android-dev` 固定授权。

### Issue 1.4 — 前端 Devices 面板 ✅ DONE

**[新] `src/lib/stores/deviceGatewayStore.ts`** — Zustand vanilla store

```typescript
interface DeviceGatewayStore {
  state: TunnelGatewayState;
  host: string;
  port: number;
  devices: TunnelDeviceDto[];

  fetchStatus: () => Promise<void>;
  startGateway: (host: string, port: number) => Promise<void>;
  stopGateway: () => Promise<void>;
  startPairing: () => Promise<PairingSession>;
  confirmPairing: (code: string, deviceId: string, deviceName: string) => Promise<void>;
  revokeDevice: (deviceId: string) => Promise<void>;
}
```

**[新] `src/lib/components/DeviceConnectionDialog.svelte`**

- 显示网关状态（idle/listening/pairing/connected/failed）
- "启用远程调试" / "禁用" 按钮
- 配对码展示（QR + 文本 + 局域网地址）
- 已配对设备列表 + 撤销按钮
- tunnel source badge 在 traffic 列表中的来源标记

### 验证清单（Phase 1 出口）

```bash
cargo check --workspace --all-targets
cargo test -p tunnel-gateway
pnpm check
```

手动验证：
1. UI 启用网关 → `netstat -an | grep 9843` 确认端口打开
2. UI 禁用网关 → 端口释放
3. 未授权设备连接 → 日志显示 `DEVICE_CLAIM rejected`
4. 配对后设备出现在 Devices 面板
5. 撤销设备 → session 关闭

---

## Phase 2: 完成隧道数据面（估算 4 个 issue）

**目标**：Android-to-desktop 流量的双向中继完整可用。

**前置依赖**：Issue 1.1（网关生命周期）、Issue 1.3（配对会话）。

### 现有代码清点

| 功能 | 位置 | 状态 |
|------|------|------|
| `StreamRegistry` half-close 跟踪 | `ingress.rs:36-78` | ✅ 已实现 |
| `handle_stream_frame` (SYN/DATA/FIN/RST) | `ingress.rs:115-144` | ✅ 已实现 |
| `StreamOpen` 解码 + TCP connect | `ingress.rs:168-190, 278-321` | ✅ 已实现 |
| `detect_protocol` (HTTP/TLS 检测) | `ingress.rs:328-350` | ✅ 已实现 |
| FIN 半关闭 | `ingress.rs:147-164` | ✅ 已实现 |
| RST 清理 | `ingress.rs:133-136` | ✅ 已实现 |
| DATA 写入 upstream socket | `ingress.rs:124-130` | ❌ **未实现** — 仅 log |
| 上行回读写入 DATA 帧 | `ingress.rs` | ❌ **未实现** |
| connect/read timeout | `ingress.rs` | ❌ **未实现** |
| 每设备最大流数限制 | `ingress.rs` | ❌ **未实现** |

### Issue 2.1 — DATA frame 双向中继 ✅ DONE

**[!] 修改 `crates/tunnel-gateway/src/ingress.rs`**

当前 `handle_stream_frame` 的 DATA 分支（L123-129）仅 log，不实际写入 upstream。需：

```rust
// 新建：active TCP connections registry
type StreamConnection = Arc<Mutex<Option<OwnedWriteHalf>>>;
struct ActiveConnections {
    conns: Mutex<HashMap<StreamKey, StreamConnection>>,
}

impl TransparentIngress {
    // 修改 handle_data_frame，实际写入上游
    async fn handle_data_frame(
        &self,
        sf: &StreamFrame,
        device_id: &DeviceId,
    ) -> anyhow::Result<()> {
        let key = (device_id.0.clone(), sf.stream_id);
        let conn = self.active_conns.get(&key)
            .ok_or_else(|| anyhow!("no active stream for DATA"))?;
        let mut write_half = conn.lock().await;
        write_half.write_all(&sf.payload).await?;
        Ok(())
    }

    // 新增：上游读取守护任务
    fn spawn_upstream_reader(
        &self,
        device_id: DeviceId,
        stream_id: u16,
        read_half: OwnedReadHalf,
        frame_sender: mpsc::UnboundedSender<StreamFrame>,
    ) -> JoinHandle<()>;
}
```

**新增 API 签名**（在 `tunnel-core` 中）：
```rust
// tunnel-core/src/framing.rs
impl StreamFrame {
    /// 构造纯 DATA 帧（无 SYN/FIN/RST）
    pub fn data(stream_id: u16, payload: Vec<u8>) -> Self;
}
```

### Issue 2.2 — 超时与流数限制 ✅ DONE

**[!] 修改 `crates/tunnel-gateway/src/ingress.rs`**

```rust
impl TransparentIngress {
    /// connect 超时（默认 5s）
    const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
    /// 空闲超时（默认 30s）
    const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
    /// 每设备最大并发流数（默认 64）
    const MAX_STREAMS_PER_DEVICE: usize = 64;
}
```

### Issue 2.3 — 错误帧定义 ✅ DONE

**[新] `crates/tunnel-core/src/error_frame.rs`**

```rust
/// 客户端可见的错误帧代码
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum FrameErrorCode {
    ConnectRefused = 0x01,
    DnsFailed = 0x02,
    Timeout = 0x03,
    PolicyRejected = 0x04,
    StreamLimit = 0x05,
    InternalError = 0xFF,
}

/// 构造错误帧载荷
pub fn error_frame_payload(code: FrameErrorCode, message: &str) -> Vec<u8>;
```

### Issue 2.4 — Android 客户端启动失败处理 ✅ DONE

**[!] 修改 `crates/tauri-plugin-tunnel/android/`**

- 控制 socket 从 VPN 递归保护
- `TunnelState.error` 渲染启动失败原因
- 连接尝试限时（如 30s），超时进入 `Failed` 状态
- 添加结构化日志点

### 验证清单（Phase 2 出口）

```bash
cargo test -p tunnel-core
cargo test -p tunnel-gateway
```

集成验证（构建合成隧道客户端）：
```text
本地 echo server (port 9999)
  ← TunnelAcceptor (port 9843)
  ← 合成隧道客户端
  ← StreamOpen tcp 127.0.0.1:9999
  ← DATA "ping\n"
  → 接收 echo 响应

预期输出：
  LISTENING → TCP_ACCEPT → TLS_OK → DEVICE_CLAIM → STREAM_OPEN → DATA_IN → DATA_OUT → PASS
```

---

## Phase 3: 隧道流量接入 Proxy/MITM（估算 4 个 issue）

**目标**：复用 Qianlier proxy engine 而非重建 HTTP 解析。

**前置依赖**：Issue 2.1（DATA 双向中继完成）。

### 现有代码清点

| 功能 | 位置 | 状态 |
|------|------|------|
| `TrafficSource::Tunnel` | `record.rs:16` | ✅ 已实现 |
| `MetadataRecord.device_id` | `record.rs:483` | ✅ 已实现 |
| `MetadataRecord.connection_id` | `record.rs:487` | ✅ 已实现 |
| `MetadataRecord.tunnel_type` | `record.rs:489` | ✅ 已实现 |
| `TrafficRecord::new_tunneled` | `record.rs:68-110` | ✅ 已实现 |
| `handle_connect_tunnel` (proxy CONNECT MITM) | `proxy/src/tunnel.rs:19` | ✅ 已实现 |
| proxy `IngressStream` trait | `crates/proxy/src/ingress.rs` | ✅ 已实现 |
| `inspection_mode` 字段 | `record.rs` + SQLite storage | ✅ 已实现 |
| `ProxyIngressAdapter` | `crates/tunnel-gateway/src/proxy_adapter.rs` | ⚠️ 诊断占位，未接入 active runtime |
| 透明 HTTP 转发（非 CONNECT 模式） | `crates/tunnel-gateway` | ❌ **未接入 proxy handler** |
| 透明 HTTPS MITM（非 CONNECT 模式） | `crates/tunnel-gateway` | ❌ **不存在** |

### Issue 3.1 — 在 MetadataRecord 中新增 `inspection_mode` 字段 ✅ DONE

**[!] 修改 `crates/proxy/src/record.rs`**

```rust
/// 流量检查模式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionMode {
    Http,            // 明文 HTTP，完整记录
    HttpsMitm,       // HTTPS MITM 解密记录
    TlsPassthrough,  // TLS 透传（不解密）
    RawTcp,          // 纯 TCP relay
    UdpUnsupported,  // UDP/QUIC 不支持
}

// 新增字段到 MetadataRecord
pub struct MetadataRecord {
    // ... 现有字段保持不变 ...
    /// 流量检查模式（Phase 3）
    pub inspection_mode: Option<InspectionMode>,
}
```

**注意**：新增序列化字段需确保 `serde(default)` + 数据库迁移兼容。

### Issue 3.2 — 定义 IngressStream trait ✅ DONE

**[新] `crates/proxy/src/ingress.rs`**

```rust
use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite};

#[async_trait]
pub trait IngressStream: AsyncRead + AsyncWrite + Send + Unpin {
    fn device_id(&self) -> &str;
    fn session_id(&self) -> &str;
    fn inspection_mode(&self) -> InspectionMode;
    fn target_host(&self) -> &str;
    fn target_port(&self) -> u16;
}
```

### Issue 3.3 — 实现透明 HTTP 转发（非 CONNECT 模式） ⚠️ PARTIAL

**[新] `crates/tunnel-gateway/src/proxy_adapter.rs`**

```rust
use proxy::ingress::IngressStream;
pub struct ProxyIngressAdapter {
    traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
}

impl ProxyIngressAdapter {
    pub fn new(handler: Arc<HttpMessageHandler>, traffic_sender: ...) -> Self;

    /// 检测 preamble 后路由到正确处理器
    pub async fn handle_stream<S: IngressStream>(
        &self,
        stream: S,
        initial_bytes: &[u8],
        client_addr: SocketAddr,
        server_addr: SocketAddr,
    ) -> anyhow::Result<()>;
}
```

当前实现只根据 `detect_protocol(initial_bytes)` 产生诊断 `TrafficRecord`，
尚未将 `initial_bytes + stream` 喂入 `HttpMessageHandler`，也没有接入
`handle_connect_tunnel()`。后续完成标准：

1. `detect_protocol(initial_bytes)` 判断 TLS/HTTP/Unknown。
2. **HTTP**：将 `initial_bytes` + stream 喂入 proxy handler，产生 `InspectionMode::Http`。
3. **TLS + MITM 启用**：调用透明 MITM 路径，产生 `InspectionMode::HttpsMitm`。
4. **TLS + MITM 禁用/SNI 不可用**：纯 relay，产生 `InspectionMode::TlsPassthrough`。
5. **Unknown**：纯 TCP relay，产生 `InspectionMode::RawTcp`。

### Issue 3.4 — 前端 tunnel source badges ✅ DONE

**[!] 修改 `src/lib/components/proxy/` (Svelte)**

Session 列表中显示来源标记：
- 隧道来源：`device_name` (如 "Pixel 8") + `tunnel_type` badge
- 检查模式标记：decrypted / passthrough / certificate-rejected / suspected-pinning / udp-unsupported

### 验证清单（Phase 3 出口）

```bash
cargo test -p proxy
cargo test -p proxy --test proxy_server_tests
cargo test -p tunnel-gateway
```

场景矩阵：

| 场景 | 预期结果 |
|------|---------|
| Explicit proxy HTTP | Full request + response record, `source=Proxy` |
| Explicit proxy HTTPS + trusted CA | CONNECT MITM, `InspectionMode::HttpsMitm` |
| Tunnel HTTP | Full record, `source=Tunnel`, device_id populated |
| Tunnel HTTPS + MITM disabled | `InspectionMode::TlsPassthrough`, metadata only |
| Tunnel HTTPS + trusted CA | `InspectionMode::HttpsMitm`, decrypted record |
| Tunnel QUIC | `InspectionMode::UdpUnsupported`, diagnostic tag |
| Desktop gateway unavailable | Client 执行 fail-open/fail-closed 策略 |

---

## 安全需求 → 代码锚点映射

| 安全需求 | 实现锚点 |
|---------|---------|
| 远程调试需 opt-in | `BindPolicy` 默认 `127.0.0.1`，`0.0.0.0` 需 UI 显式启用 |
| 未配对流量不得处理 | `TunnelAcceptor::handle_connection` L60 → `session_manager.is_device_authorized()` 检查 |
| 配对码过期且一次性 | `SessionManager::start_pairing()` 返回 `expires_at: Instant + 120s`，`confirm_pairing()` 后移除 |
| 设备身份基于公钥 | `authorize_device_with_key(name, public_key_hex)` 要求 `public_key_hex: Some(...)` |
| 撤销 → 关闭 session + 删除 token | `SessionManager::revoke_device()` L137-143 已同时清理 |
| 网关日志不暴露 raw body | `TransparentIngress` 只 record `target.host:port`，不 dump payload |

---

## 工作拆分（issue 顺序，共 12 个）

1. **Issue 1.1** — 网关生命周期（idle/starting/listening/... + Tauri 事件）
2. **Issue 1.2** — 绑定策略（`127.0.0.1`/`0.0.0.0` + 端口冲突检测）
3. **Issue 1.3** — 配对会话模型（6 位码 + 过期 + 移除固定授权）
4. **Issue 1.4** — Devices store + UI 面板
5. **Issue 2.1** — DATA frame 双向中继（upstream 写 + 回读 + active connections registry）
6. **Issue 2.2** — 超时与流数限制（connect timeout, idle timeout, max streams per device）
7. **Issue 2.3** — 错误帧定义（`FrameErrorCode` 枚举 + 编码）
8. **Issue 2.4** — Android 客户端启动失败处理 + 结构化日志
9. **Issue 3.1** — `InspectionMode` 枚举 + `MetadataRecord` 扩展
10. **Issue 3.2** — `IngressStream` trait + `ProxyIngressAdapter`
11. **Issue 3.3** — 透明 HTTP/HTTPS 分流实现
12. **Issue 3.4** — 前端 tunnel source badges

---

## Phase 间依赖关系

```mermaid
flowchart TD
    subgraph Phase1["Phase 1: 产品化"]
        I1_1["1.1 生命周期"] --> I1_2["1.2 绑定策略"]
        I1_1 --> I1_3["1.3 配对模型"]
        I1_3 --> I1_4["1.4 Devices UI"]
    end

    subgraph Phase2["Phase 2: 数据面"]
        I2_1["2.1 DATA 双向中继"]
        I2_2["2.2 超时/流限制"]
        I2_3["2.3 错误帧"]
        I2_4["2.4 Android 客户端"]
        I1_1 --> I2_1
        I1_3 --> I2_4
    end

    subgraph Phase3["Phase 3: Proxy 集成"]
        I3_1["3.1 InspectionMode"]
        I3_2["3.2 IngressStream trait"]
        I3_3["3.3 透明分流"]
        I3_4["3.4 UI badges"]
        I2_1 --> I3_3
        I3_1 --> I3_2
        I3_2 --> I3_3
        I3_3 --> I3_4
    end
```

---

## 全局验证（Phase 完成后运行）

```bash
cargo check --workspace --all-targets
cargo test -p tunnel-core
cargo test -p tunnel-gateway
cargo test -p proxy
cargo test -p proxy --test proxy_server_tests
cargo clippy --lib -p tunnel-gateway
cargo fmt --all -- --check
```

---

## Definition of Done

1. 用户可在 Devices 面板启用/禁用远程调试（端口生命周期受控件控制）
2. 配对是显式的（6 位码 + 120s 过期）、可见的、可撤销的、持久的（JSON 文件）
3. Android tunnel 模式可加载纯 HTTP 端点通过桌面网关（双向中继完整）
4. Explicit proxy HTTPS 检查在 CA 信任时正常工作（`InspectionMode::HttpsMitm`）
5. 不支持和被阻断的 HTTPS 场景给出诊断标记（`InspectionMode::TlsPassthrough` + tag）
6. 桌面不可用时客户端按配置策略执行 fail-open/fail-closed
7. 测试覆盖 framing、session 生命周期、relay 清理、proxy 流量发射、IPC DTO
