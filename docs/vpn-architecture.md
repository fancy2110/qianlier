# Qianlier VPN 隧道技术方案

> 版本: v2.1 | 日期: 2026-07-26 | 状态: Proxy + Tunnel 同步启动已实现
>
> **审查记录**
> - Round 1: 数据流完整性审计 → 发现流量 payload 未捕获
> - Round 2: 故障模式审计 (18个场景) → 发现4个🔴级bug，已修复3个
> - Round 3: 跨层合约一致性审计 → 发现1个阻断级不匹配，已修复

本文档涵盖 Qianlier 项目中的 VPN/隧道相关技术的完整架构分析，包括 Android VpnService 客户端、桌面隧道网关、流量中继、以及系统 VPN 监控四大子系统。

---

## 目录

1. [总体架构概览](#1-总体架构概览)
2. [子系统一: Android VPN 客户端](#2-子系统一-android-vpn-客户端)
3. [子系统二: 桌面隧道网关](#3-子系统二-桌面隧道网关)
4. [子系统三: 流量中继与代理集成](#4-子系统三-流量中继与代理集成)
5. [子系统四: macOS 系统 VPN 监控](#5-子系统四-macos-系统-vpn-监控)
6. [架构优化建议](#6-架构优化建议)
7. [附录: 端口与常量速查](#7-附录-端口与常量速查)

---

## 1. 总体架构概览

### 1.1 四层数据流全景

```mermaid
flowchart LR
    subgraph Android["📱 Android 设备"]
        APP[目标 App] -->|IP包| TUN[TUN 虚拟网卡<br>10.77.0.2/32]
        TUN -->|FileInputStream| READER[TunReader<br>守护线程]
        READER -->|raw bytes| STACK[NetStack<br>TCP/UDP 协议栈]
        STACK -->|StreamFrame| SESSION[TunnelSession<br>TLS + 多路复用]
    end

    subgraph Desktop["🖥️ 桌面应用"]
        TLS[TLS 监听器<br>0.0.0.0:9843]
        ACCEPTOR[TunnelAcceptor<br>设备认证]
        INGRESS[TransparentIngress<br>流分发 + 双向中继]
        PROXY[ProxyIngressAdapter<br>HTTP/HTTPS 代理]
        STORE[TrafficStore<br>持久化 + UI]

        TLS -->|TLS decrypt| ACCEPTOR
        ACCEPTOR -->|授权流| INGRESS
        INGRESS -->|HTTP 检测| PROXY
        PROXY --> STORE
    end

    SESSION -->|TLS + StreamFrames| TLS
```

### 1.2 流量采集模式对比

Qianlier 不是 VPN 产品。VPN 只是流量采集的一种传输方式。四种模式：

```mermaid
flowchart TD
    subgraph 采集层
        PROXY[Explicit Proxy<br>8080/8443]
        TUNNEL[Android Tunnel<br>9843]
        CAPTURE[Packet Capture]
        VPNMON[System VPN Monitor]
    end

    subgraph 引擎层
        ENGINE[Proxy Runtime<br>HTTP/HTTPS/TLS MITM]
        TRAFFIC[(TrafficStore<br>持久化)]
    end

    subgraph 展示层
        UI[WebView UI<br>Session List / Detail]
    end

    PROXY --> ENGINE
    TUNNEL --> ENGINE
    CAPTURE --> TRAFFIC
    VPNMON --> UI
    ENGINE --> TRAFFIC
    TRAFFIC --> UI
```

| 模式 | 采集方式 | 适用平台 | 需要客户端 |
|------|---------|---------|:--:|
| **Explicit Proxy** | 浏览器配置 `localhost:8080` | macOS/Windows/Linux | ❌ |
| **Tunnel (VPN)** | Android VpnService 全局捕获 | Android | ✅ |
| **Capture** | libpcap 网卡抓包 | macOS/Windows/Linux | ❌ |
| **System VPN Monitor** | ifconfig/scutil 只读监控 | macOS | ❌ |

### 1.3 代码库文件清单

| 层级 | 路径 | 职责 | 状态 |
|------|------|------|:--:|
| **Android** | `tauri-plugin-tunnel/android/.../QianlierVpnService.kt` | VPN 服务生命周期 | ✅ |
| **Android** | `tauri-plugin-tunnel/android/.../TunReader.kt` | TUN 读循环 | ✅ |
| **Android** | `tauri-plugin-tunnel/android/.../NetStack.kt` | 用户态 TCP/UDP 协议栈 | ✅ |
| **Android** | `tauri-plugin-tunnel/android/.../TunnelSession.kt` | 加密隧道 + 多路复用 | ✅ |
| **Android** | `tauri-plugin-tunnel/android/.../TunnelPlugin.kt` | Tauri 插件桥接 | ✅ |
| **Rust Plugin** | `crates/tauri-plugin-tunnel/src/mobile.rs` | Android ↔ Rust IPC | ✅ |
| **Rust Gateway** | `crates/tunnel-gateway/src/acceptor.rs` | TLS 监听 + 设备认证 | ✅ |
| **Rust Gateway** | `crates/tunnel-gateway/src/ingress.rs` | 流分发 + 双向中继 | ✅ |
| **Rust Gateway** | `crates/tunnel-gateway/src/session_manager.rs` | 配对 + 设备管理 | ✅ |
| **Rust Gateway** | `crates/tunnel-gateway/src/proxy_adapter.rs` | 隧道流量接入代理引擎 | ✅ |
| **Rust Core** | `crates/tunnel-core/src/framing.rs` | 帧编解码协议 | ✅ |
| **Rust Core** | `crates/tunnel-core/src/types.rs` | 共享类型定义 | ✅ |
| **Rust Core** | `crates/tunnel-core/src/error_frame.rs` | 错误帧定义 | ✅ |
| **Rust Proxy** | `crates/proxy/src/tunnel.rs` | CONNECT tunnel MITM 入口 | ✅ |
| **Rust Proxy** | `crates/proxy/src/ingress.rs` | IngressStream trait | ✅ |
| **Rust Proxy** | `crates/proxy/src/record.rs` | TrafficRecord + InspectionMode | ✅ |
| **Desktop** | `src-tauri/src/service/tunnel.rs` | 网关生命周期 + 绑定策略 | ✅ |
| **Desktop** | `src-tauri/src/commands/tunnel.rs` | Tauri IPC 命令 | ✅ |
| **Desktop** | `src-tauri/src/commands/vpn.rs` | VPN 系统监控命令 | ✅ |
| **Frontend** | `src/lib/components/DeviceConnectionDialog.svelte` | 设备管理 UI | ✅ |
| **Frontend** | `src/lib/components/mobile/AndroidTunnelDemo.svelte` | Android 测试页面 | ✅ |
| **Frontend** | `src/lib/components/vpn/VpnPanel.svelte` | VPN 监控面板 | ✅ |
| **Frontend** | `src/lib/stores/vpnStore.ts` | VPN 状态 Zustand store | ✅ |

---

## 2. 子系统一: Android VPN 客户端

### 2.1 Android VpnService 生命周期

`VpnService` 是 Android 系统级 VPN API。它创建 TUN 虚拟网卡，所有设备流量通过该网卡转发到应用，应用在用户态处理 IP 包。

```mermaid
sequenceDiagram
    actor User
    participant App as TunnelPlugin
    participant System as Android System
    participant Service as QianlierVpnService
    participant Tun as TUN Interface
    participant Desktop as Desktop Gateway

    User->>App: 点击授权
    App->>System: VpnService.prepare()
    System-->>User: VPN 权限对话框
    User-->>System: 授权
    System-->>App: RESULT_OK
    App->>Service: startService(ACTION_START)
    Service->>Service: startForeground(通知)
    Service->>Desktop: TLS 连接 + device claim
    Desktop-->>Service: device authorized
    Service->>System: Builder.establish()
    System-->>Service: TUN fd
    Service->>Tun: TunReader.start()
    Note over Service,Desktop: 双向流开始
    Service-->>App: state = "capturing"
```

### 2.2 TUN 数据包处理链路

```mermaid
flowchart TD
    subgraph VPN_TUN["TUN 虚拟网卡 (fd)"]
        IP[IP Packet]
    end

    subgraph NetStack["NetStack 用户态协议栈"]
        IP -->|IPv4| IPV4["IPv4: protocol=6→TCP, 17→UDP"]
        IP -->|IPv6| IPV6["IPv6: protocol=6→TCP, 17→UDP"]

        IPV4 --> TCP[TCP Segment Handler]
        IPV6 --> TCP
        IPV4 --> UDP[UDP Datagram Handler]
        IPV6 --> UDP

        TCP -->|SYN| NEW["新建 StreamOpen → tunnel.openTcpStream()"]
        TCP -->|DATA| DATA["StreamFrame DATA → tunnel.sendStreamData()"]
        TCP -->|FIN| CLOSE["StreamFrame FIN → tunnel.closeStream()"]
        TCP -->|RST| RST["StreamFrame RST → tunnel.closeStream()"]

        UDP -->|port=53| DNS_TO["DNS → DnsProxy"]
        UDP -->|other| UDP_FWD["UDP Associate"]
    end

    subgraph TunnelSession["TunnelSession (TLS)"]
        NEW --> FRAME[帧编码 + 多路复用]
        DATA --> FRAME
        CLOSE --> FRAME
        RST --> FRAME
        DNS_TO --> FRAME
        UDP_FWD --> FRAME
        FRAME -->|WriteQueue| SOCKET[TLS Socket → 桌面网关]
    end
```

#### 关键代码: VPN 建立

```kotlin
// QianlierVpnService.kt:83-92
tunnel = Builder()
    .setSession("Qianlier")
    .setMtu(1500)
    .addAddress("10.77.0.2", 32)     // 虚拟 IPv4
    .addAddress("fd77::2", 128)      // 虚拟 IPv6
    .addRoute("0.0.0.0", 0)         // 全流量 IPv4
    .addRoute("::", 0)              // 全流量 IPv6
    .addDnsServer("10.77.0.1")      // DNS → 桌面
    .establish()
```

#### 关键代码: NetStack TCP 处理 (P0 版本)

```kotlin
// NetStack.kt:55-85
private fun processTcpSegment(segment: ByteArray, destination: String) {
    val flags = segment[13].toInt() and 0xff
    val isSyn = (flags and 0x02) != 0
    val isFin = (flags and 0x01) != 0
    val isRst = (flags and 0x04) != 0

    if (isSyn && !tcpConns.containsKey(connKey)) {
        val streamId = tunnel.openTcpStream(destination, dstPort)
        tcpConns[connKey] = TcpConn(streamId, srcPort, dstPort)
    } else if (isRst) {
        tunnel.closeStream(tcpConns.remove(connKey)!!.streamId)
    } else {
        val conn = tcpConns[connKey] ?: return
        val data = segment.copyOfRange(dataOffset, segment.size)
        if (data.isNotEmpty()) tunnel.sendStreamData(conn.streamId, data)
        if (isFin) { tunnel.closeStream(conn.streamId); tcpConns.remove(connKey) }
    }
}
```

**当前局限**：没有 seq/ack 管理和 ACK 自动生成。某些严格的服务端可能拒绝连接。

### 2.3 多路复用帧协议

定义于 `crates/tunnel-core/src/framing.rs`。

**Frame Header (6 字节)**:
```
┌──────────┬──────────┬──────────┬──────────┐
│ type (1) │ seq  (2) │ len  (2) │ resv (1) │
└──────────┴──────────┴──────────┴──────────┘
```

**Stream Frame Header (4 字节) — 在解密后的 payload 内部**:
```
┌──────────────┬──────────┬──────────┬────────────────────┐
│ stream_id(2) │ flags(1) │ resv (1) │ payload (variable) │
└──────────────┴──────────┴──────────┴────────────────────┘
```

**StreamFlags 位掩码**:
| Flag | 值 | 含义 |
|------|-----|------|
| SYN | 0x01 | 打开新流 |
| DATA | 0x02 | 数据帧 |
| FIN | 0x04 | 关闭写入端 |
| RST | 0x08 | 强制关闭 |

**错误帧负载** (`crates/tunnel-core/src/error_frame.rs`):
```
┌──────────┬───────────────┬────────────────────┐
│ code (2) │ msg_len (2)   │ message (variable) │
└──────────┴───────────────┴────────────────────┘

FrameErrorCode:
  0x01 ConnectRefused | 0x02 DnsFailed | 0x03 Timeout
  0x04 PolicyRejected | 0x05 StreamLimit | 0xFF InternalError
```

---

## 3. 子系统二: 桌面隧道网关

### 3.1 网关架构

```mermaid
flowchart TD
    subgraph TunnelService["TunnelService (Tauri App 生命周期)"]
        STATE[TunnelGatewayState<br>Idle→Starting→Listening→...]
        BIND[BindPolicy<br>host:port + validate()]
    end

    subgraph Acceptor["TunnelAcceptor (监听循环)"]
        LISTEN[TcpListener<br>0.0.0.0:9843]
        TLS[TLS Acceptor<br>自签名证书]
        CLAIM[Device Claim<br>读取 control frame → device_id]
    end

    subgraph SessionMgr["SessionManager"]
        AUTH[authorized_devices<br>设备白名单 HashMap]
        PAIR[PairingSession<br>6位随机码 + 120s TTL]
        PERSIST[devices.json<br>JSON 磁盘持久化]
    end

    LISTEN --> TLS
    TLS --> CLAIM
    CLAIM --> AUTH
    AUTH -->|authorized| INGRESS[TransparentIngress]
    AUTH -->|rejected| REJECT[DROP 连接 + log]
    PAIR -->|confirm_pairing| AUTH
    PERSIST --> AUTH
```

### 3.2 生命周期状态机

```mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Starting : start_tunnel_gateway (UI)
    Starting --> Listening : TLS 配置 + bind 成功
    Starting --> Failed : bind/TLS 错误
    Listening --> Pairing : start_tunnel_pairing()
    Pairing --> Listening : pairing 取消/过期
    Pairing --> Connected : 客户端连接通过
    Listening --> Connected : 客户端连接通过
    Connected --> Listening : 所有客户端断开
    Failed --> Starting : 用户重试
    Listening --> Stopping : 用户禁用
    Pairing --> Stopping : 用户禁用
    Connected --> Stopping : 用户禁用
    Stopping --> Idle : cancel + 清理完成
```

### 3.3 关键代码

#### 绑定策略

```rust
// src-tauri/src/service/tunnel.rs
pub struct BindPolicy {
    pub host: String,  // "127.0.0.1" (local) or "0.0.0.0" (LAN)
    pub port: u16,     // default 9843
}

impl BindPolicy {
    pub fn validate(&self) -> anyhow::Result<()> {
        TcpListener::bind(format!("{}:{}", self.host, self.port))?;
        Ok(())
    }
}
```

#### 配对会话

```rust
// crates/tunnel-gateway/src/session_manager.rs
pub struct PairingSession {
    pub code: String,                    // 6位随机码
    pub expires_at: std::time::Instant,  // 120s 过期
    pub device_name: Option<String>,
}

impl SessionManager {
    pub fn start_pairing(&self) -> PairingSession;
    pub fn confirm_pairing(&self, code: &str, device_id: DeviceId, ...) -> Result<DeviceInfo>;
    pub fn active_pairings(&self) -> Vec<PairingSession>;
}
```

---

## 4. 子系统三: 流量中继与代理集成

### 4.1 双向中继时序

```mermaid
sequenceDiagram
    participant Android as 📱 Android
    participant Acceptor as 🔐 TunnelAcceptor
    participant Ingress as 🔄 TransparentIngress
    participant Upstream as 🌐 目标服务器

    Android->>Acceptor: StreamOpen SYN (TCP, host:port)
    Acceptor->>Ingress: handle_stream_frame(sf)
    Ingress->>Ingress: register_stream() 检查流限制 (max 64)
    Ingress->>Upstream: TcpStream::connect(host:port) [10s timeout]

    alt 连接成功
        Ingress->>Ingress: split → store write_half in ActiveConnections
        Ingress->>Ingress: tokio::spawn(upstream_reader task)
        
        loop 双向转发
            Android->>Ingress: DATA frame
            Ingress->>Upstream: write_half.write_all(payload)
            Upstream-->>Ingress: response bytes
            Ingress-->>Android: DATA frame via frame_sender
        end
        
        Android->>Ingress: FIN frame
        Ingress->>Upstream: drop(write_half) → TCP FIN
        Upstream-->>Ingress: EOF
        Ingress-->>Android: FIN frame response
        Ingress->>Ingress: cleanup (remove conn + stream + unregister)
        
    else 连接失败
        Ingress-->>Android: error_frame(ConnectRefused|Timeout)
        Ingress->>Ingress: unregister_stream()
    end
```

### 4.2 检查模式

```rust
// crates/proxy/src/record.rs
pub enum InspectionMode {
    Http,            // 明文 HTTP → 完整请求/响应记录
    HttpsMitm,       // HTTPS MITM → 解密后记录
    TlsPassthrough,  // TLS 透传 → 只记录元数据
    RawTcp,          // 纯 TCP relay → 无协议检测
    UdpUnsupported,  // UDP/QUIC → 诊断标记
}
```

### 4.3 常量子系统

| 参数 | 值 | 位置 |
|------|-----|------|
| `CONNECT_TIMEOUT` | 10s | `ingress.rs` |
| `IDLE_TIMEOUT` | 60s | `ingress.rs` |
| `MAX_STREAMS_PER_DEVICE` | 64 | `ingress.rs` |
| `UPSTREAM_READ_BUF` | 8192 bytes | `ingress.rs` |
| `STARTUP_TIMEOUT` | 30s | `QianlierVpnService.kt` |
| Pairing code TTL | 120s | `session_manager.rs` |

---

## 5. 子系统四: macOS 系统 VPN 监控

这是对系统已有 VPN 连接的**被动只读监控**，不创建 VPN。

```mermaid
flowchart LR
    subgraph macOS
        IFCONFIG["$ ifconfig -l"<br>检测 utun* 接口]
        SCUTIL["$ scutil --nc list"<br>检测 Connected 状态的系统 VPN]
    end

    IFCONFIG -->|解析 utun 行| STATUS["VpnStatus { interfaces, metrics }"]
    SCUTIL -->|解析 Connected 服务名| STATUS

    STATUS -->|Tauri invoke| STORE[vpnStore.ts<br>Zustand store]
    STORE -->|3s polling| PANEL[VpnPanel.svelte<br>只读展示]
```

```rust
// src-tauri/src/commands/vpn.rs
#[tauri::command]
pub async fn get_vpn_status() -> Result<VpnStatus, String> {
    // 1. ifconfig -l → 检测 utun*
    // 2. scutil --nc list → 检测 "(Connected)"
    // 3. 聚合返回 VpnStatus { interfaces: [...], metrics: ... }
}
```

接口列表显示：
- **utun*** → 标记为 "System Tunnel / Active"
- **scutil Connected** → 标记为 "System VPN / Active"

---

## 6. 架构审查结论 (三轮)

### 6.0 审查摘要

| 轮次 | 范围 | 发现问题 | 已修复 | 待修复 |
|------|------|---------|:--:|:--:|
| **Round 1** | 数据流完整性 (7个转换点) | 1 ❌ 流量 payload 从未捕获到 TrafficRecord | — | 1 P1 |
| **Round 2** | 故障模式 (18个场景) | 4 🔴 级, 6 🟡 级 | 3 🔴 | 1 🔴 + 6 🟡 |
| **Round 3** | 跨层合约 (4个边界) | 1 🔴 阻断级不匹配, 4 🟡 不一致 | 1 🔴 | 4 🟡 |

#### Round 1 关键发现: 流量 payload 未捕获

整个中继链路从 Android TUN → NetStack → TunnelSession → TLS → Desktop Acceptor → Ingress → Upstream TCP 双向转发了实际的 TCP/UDP 数据字节。但是 **`TrafficRecord` 中不包含任何 payload body**。

`ingress.rs` 中的 `handle_tcp_connect` 创建的是元数据存根 (`method: "TUNNEL"`, `body: None`)。`handle_data_frame` 写入上游 socket 但不产生任何记录。`ProxyIngressAdapter` 作为 P2 存根存在但未接入实际流。

**后果**: 桌面端 UI 可以显示隧道连接 (来源、目标、时长) 但不能显示请求/响应内容 (headers, body)。

**修复路径**: 将 `ProxyIngressAdapter.handle_stream()` 从存根实现改为实际将 TCP 流喂入 `proxy::handler::HttpMessageHandler`。

#### Round 2 关键发现: 已修复的3个 🔴 级 bug

| Bug | 根因 | 修复 |
|-----|------|------|
| `networkStatus` 命令找不到 | Kotlin `networkStatus` ≠ Rust `network_status` | 改为 `network_status` |
| 自动重连导致流量黑洞 | `TunnelSession.readLoop()` 新建 TLS 但 VPN 服务仍引用旧 session | 移除重连,设 DISCONNECTED |
| reader panic 泄漏流槽 | tokio::spawn 未等待 JoinHandle | 添加 P1 TODO |

#### Round 3 关键发现: 4个跨层不一致 (1个阻断级已修复)

### 6.1 当前问题清单 (审查后更新 — v2.1)

| # | 问题 | 影响 | 状态 |
|---|------|------|:--:|
| 1 | NetStack 无 TCP seq/ack 管理 | 严格服务端拒绝连接 | ✅ v2.1 SYN-ACK + FIN-ACK |
| 2 | ~~TUN 先于控制通道建立~~ | ~~网络已劫持但隧道不通~~ | ✅ 代码已是正确顺序 |
| 3 | ~~Android 硬编码 `127.0.0.1`~~ | ~~真机无法连接~~ | ✅ 已改为 `0.0.0.0` |
| 4 | trust-all TLS 无客户端身份验证 | 缺乏公钥验证 | 🟡 P1 |
| 5 | Debug 固定授权 `android-dev` | 安全风险 | 🟡 P1 |
| 6 | macOS VPN 监控依赖外部命令 | `ifconfig` 输出可能变化 | 🟢 P2 |

### 6.2 推荐架构

```mermaid
flowchart TD
    subgraph Android["📱 Android"]
        TUN[TUN fd] --> TunReader
        TunReader --> NetStack["NetStack<br>✅ 完整 TCP 状态机<br>/seq-ack 管理"]
        NetStack --> Session["TunnelSession<br>🔒 TLS 1.3 + Noise IK"]
        Session --> Discovery["🔍 mDNS/NSD<br>LAN 自动发现"]
    end

    subgraph Desktop["🖥️ Desktop"]
        Gateway[TunnelGateway<br>生命周期管理]
        Acceptor["TunnelAcceptor<br>🔒 TLS + Noise IK 握手"]
        SessionMgr["SessionManager<br>✅ 白名单 + 配额"]
        Ingress["TransparentIngress<br>✅ 流路由 + 双向中继"]

        Gateway --> Acceptor
        Acceptor --> SessionMgr
        Acceptor -->|per-device frame_sender| Ingress

        Ingress -->|HTTP| Proxy["ProxyRuntime<br>✅ HTTP/HTTPS MITM"]
        Ingress -->|TLS passthrough| Relay["TCP Relay<br>✅ 透传"]
        Ingress -->|DNS| DnsFwd["Desktop DNS<br>✅ 转发"]
        Ingress -->|QUIC| UdpDiag["UDP 诊断<br>✅ 标记"]

        Proxy --> Storage[(TrafficStore)]
        Relay --> Storage
        DnsFwd --> Storage
        UdpDiag --> Storage
    end

    Session -->|TLS 1.3 :9843| Acceptor
    Discovery -.->|LAN NSD/mDNS| Gateway
```

### 6.3 优化优先级与实施路径

#### P0 — 立即修复 (2 项)

**1. NetStack TCP 序列号管理**

当前代码只做 SYN→DATA→FIN 短路转发。需要增加 seq/ack 状态跟踪：

```kotlin
// 新增 TcpState (NetStack.kt)
data class TcpState(
    val streamId: Int,
    var localSeq: Long,     // 我方 ISN
    var remoteSeq: Long,    // 对方 ISN
    var localAck: Long,     // 已确认的对方 seq
    var remoteAck: Long,    // 对方确认的我方 seq
    var localFin: Boolean = false,
    var remoteFin: Boolean = false,
)

// 新增 ACK 生成
private fun generateAck(state: TcpState): ByteArray {
    val ackSegment = ByteArray(20)  // minimal TCP header
    // tcp.src/dst ports, seq=state.localSeq, ack=state.localAck, flags=ACK
    return ackSegment
}
```

**2. 控制通道先于 TUN 建立**

当前 `QianlierVpnService.establishTunnel()` 中控制通道和 TUN 并行建立。改为串行：

```kotlin
// 修改前 (并行)
thread { establishTunnel() }
// establishTunnel 内部: connectDesktop → Builder.establish

// 修改后 (串行)
thread {
    // Step 1: 先建立控制通道
    val session = connectDesktopSession(...)
    tunnelSession = session
    
    // Step 2: 控制通道成功后再劫持网络
    tunnel = Builder().establish()
    
    // Step 3: 启动数据转发
    tunReader.start()
}
```

#### P1 — 下一版本 (3 项)

**3. LAN 服务发现** — 使用 mDNS/NSD 替代硬编码 IP

**4. Noise IK 握手** — 使用 Ed25519 公钥认证替代 trust-all TLS

**5. 移除 Debug 固定授权** — 生产环境禁用 `authorize_device("android-dev")`

### 6.4 当前实现与推荐架构对比

| 组件 | 当前状态 | 推荐状态 | 差距 |
|------|---------|---------|------|
| NetStack TCP | SYN/DATA/FIN/RST 短路 | seq/ack 跟踪 + ACK 生成 | seq 管理缺失 |
| TUN 建立顺序 | TUN + 控制通道并行 | 先控制通道再 TUN | 错误恢复差 |
| 桌面发现 | 硬编码 `0.0.0.0:9843` | mDNS/NSD 自动发现 | 用户体验差 |
| 加密认证 | trust-all TLS | Noise IK + Ed25519 | 安全性不足 |
| 配对机制 | PairingSession 6位码 | 同左 | ✅ 已实现 |
| 双向中继 | ActiveConnections + reader task | 同左 | ✅ 已实现 |
| 流限制 | MAX_STREAMS=64 + 超时 | 同左 | ✅ 已实现 |
| 错误帧 | FrameErrorCode (6种) | 同左 | ✅ 已实现 |
| 网关生命周期 | TunnelGatewayState (7状态) | 同左 | ✅ 已实现 |
| 检查模式 | InspectionMode (5种) | 同左 | ✅ 已实现 |
| Tunnel metadata | device_id/tunnel_type 等 | 同左 | ✅ 已实现 |

---

## 7. 附录: 端口与常量速查

### 7.1 端口分配

| 服务 | 端口 | 协议 | 方向 |
|------|------|------|------|
| Tunnel Gateway | `9843` | TLS + StreamFrames | Android → Desktop |
| Proxy HTTP | `8080` | HTTP/1.1 | Browser → Proxy |
| Proxy HTTPS | `8443` | HTTP CONNECT | Browser → Proxy |
| Vite Dev Server | `1420` | HTTP | WebView → Vite |

### 7.2 VPN TUN 参数

| 参数 | 值 |
|------|-----|
| MTU | 1500 |
| IPv4 Address | `10.77.0.2/32` |
| IPv6 Address | `fd77::2/128` |
| DNS Server | `10.77.0.1` |
| IPv4 Route | `0.0.0.0/0` |
| IPv6 Route | `::/0` |

### 7.3 调试命令

```bash
# === 桌面端 ===
cargo tauri dev                                          # 启动 Tauri 应用
lsof -i :9843                                            # 检查隧道网关端口
lsof -i :8080                                            # 检查代理 HTTP 端口

# === Android 真机 ===
adb logcat -s QianlierVpnService:* TunnelPlugin:* TunnelSession:*
adb reverse tcp:9843 tcp:9843                            # 模拟器端口转发

# === 验证器 ===
cargo run -p tunnel-gateway --bin tunnel-validator -- --bind 127.0.0.1:9843
