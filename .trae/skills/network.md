# 网络编程技能参考（Qianlier 项目向）

> **目标**：为本项目的网络相关代码（代理、抓包、TLS）提供一致的实现参考。

---

## 1. 本项目网络组件架构

```
[外部客户端] ──HTTP/HTTPS──→ [ProxyServer (crates/proxy)]
                                 │
                                 ├→ Handler: 解析请求、SNI 检查
                                 ├→ Forwarder: 转发到上游服务器
                                 ├→ Recorder: TrafficRecord 序列化
                                 ├→ Storage: SQLite 持久化
                                 └→ mpsc::Sender → ProxyService → UI

[网卡设备] ──pcap 抓包──→ [CoreService]
                              └→ Device::list() → DeviceInfo

[rpxy-lib] 参考实现：
  ├→ HTTP3/QUIC (quinn/s2n-quic)
  ├→ 负载均衡 (round-robin / sticky cookie)
  ├→ 缓存 (LRU + disk)
  ├→ 合成响应 (synthetic_response)
  └→ 消息处理 (header/utils/handler)
```

## 2. 代理核心模式

### 2.1 ProxyServer 生命周期
```
ProxyConfig → ProxyOptions → start_proxy() → ProxyRuntime
                                                │
                                    ┌───────────┴───────────┐
                                    │ .run() → channel rx   │
                                    │ .shutdown()            │
                                    └───────────────────────┘
```

### 2.2 TrafficRecord 结构（核心数据模型）
```rust
// crates/proxy 导出，UI 层通过 proxy crate 引用
pub struct TrafficRecord {
    pub id: Uuid,
    pub timestamp: DateTime<Utc>,
    pub request: RequestRecord,     // method, host, path, headers, body
    pub response: Option<ResponseRecord>,  // status_code, headers, body
    pub metadata: TrafficMetadata,  // tls_enabled, duration, etc.
    pub timing: TrafficTiming,      // connect_time, request_time, response_time
}
```

### 2.3 ProxyConfig → ProxyOptions 转换
```rust
// 从 DaoSettings 构建代理配置
let config = ProxyConfig::from_dao_settings(&daoSettings);
let options = ProxyOptions::new(config)
    .with_storage(storage_enabled)
    .with_capture_body(capture_body)
    .with_max_body_size(max_body_capture_size);
```

## 3. TLS 处理

### 3.1 本项目 TLS 栈
```
客户端 ← TLS → ProxyServer (rustls + tokio-rustls)
ProxyServer ← TLS → 上游服务器 (hyper-rustls)
```

### 3.2 TLS 依赖
```toml
rustls = { version = "0.23" }
tokio-rustls = "0.26"
hyper-rustls = { version = "0.27", features = ["http1", "http2"] }
```

### 3.3 SNI 一致性检查
```rust
// 代理必须验证 TLS SNI 与 HTTP Host 头一致
if config.sni_consistency {
    verify_sni_matches_host(sni, host_header)?;
}
```

## 4. pcap 抓包层

```rust
// 设备枚举
let devices = pcap::Device::list()?;
for dev in devices {
    let info = DeviceInfo::from_pcap_device(dev);
}

// CaptureContext（待实现完整抓包逻辑）
let context = CaptureContext::from_source(&source, None)?;
```

## 5. HTTP 协议支持

| 协议 | 当前状态 | 实现位置 |
|------|---------|---------|
| HTTP/1.1 | ✅ 已实现 | crates/proxy (hyper 1.x) |
| HTTPS (TLS) | ✅ 已实现 | crates/proxy (rustls) |
| HTTP/2 | ✅ hyper 原生支持 | crates/proxy (hyper) |
| HTTP/3 (QUIC) | 📋 参考实现 | rpxy-lib (quinn/h3) |

## 6. 反向代理模式（待开发）

```
[客户端] ──→ [Qianlier 反向代理] ──→ [后端容器 A]
                                   ├─→ [后端容器 B]
                                   └─→ [后端容器 C]

参考 rpxy-lib/src/backend/：
  load_balance/  → 负载均衡策略
  upstream.rs    → 上游服务器管理
```

## 7. 安全实践

### 7.1 代理安全
- ✅ TLS 加密所有外部连接
- ✅ SNI 一致性校验（防止 Host 伪造）
- ✅ 请求大小限制（max_body_capture_size）
- ✅ 连接数限制（max_clients）
- ✅ 超时控制（proxy_idle_timeout / upstream_idle_timeout）

### 7.2 抓包安全
- 📋 本地流量仅记录，不外传
- 📋 敏感 Header 脱敏（Authorization, Cookie）

## 8. 常见网络调试

```bash
# 测试代理是否运行
curl -x http://localhost:8080 https://example.com

# 查看代理日志
RUST_LOG=proxy=trace cargo run

# 测试 TLS 代理
curl -x https://localhost:8443 --proxy-insecure https://example.com

# 查看端口占用
lsof -i :8080
lsof -i :8443
```
