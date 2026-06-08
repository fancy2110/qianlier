# 代理服务架构重构方案

## 一、当前架构问题总结

### 1.1 核心问题（来自全面代码审查）

| # | 问题 | 严重度 | 位置 |
|---|------|--------|------|
| 1 | `HttpMessageHandler` 上帝对象（10 字段，12+ 职责） | 🔴 | handler.rs:27-38 |
| 2 | 无中间件管道 — 处理步骤硬编码顺序执行 | 🔴 | handler.rs:204-366 |
| 3 | 协议路由仅靠 `if CONNECT` 判断，无扩展性 | 🔴 | handler.rs:87-89 |
| 4 | Body 捕获总是全部缓冲，不支持流式 | 🟡 | handler.rs:403-474 |
| 5 | Forwarder 无 HTTP/3 分支 | 🟡 | forwarder.rs:47-49 |
| 6 | `is_hop_by_hop_header` 重复实现 | 🟡 | handler.rs:503 / reverse_proxy.rs:293 |
| 7 | CONNECT 流量记录绕过 handler 管线 | 🟡 | tunnel.rs:184-208 |
| 8 | Hyper 类型深度耦合到处理路径 | 🟡 | handler.rs:80-85, server.rs:78 |
| 9 | 不可在无 GUI 环境下独立测试 | 🔴 | 依赖 GPUI Global trait, Service, App |
| 10 | 协议扩展需修改核心代码 | 🔴 | 无 ProtocolHandler trait |

---

## 二、目标架构设计

### 2.1 核心原则

1. **协议无关核心 + 协议适配器**：核心处理管线不依赖 HTTP 版本，协议差异由 Adapter 层封装
2. **中间件管道**：所有请求/响应处理通过可组合的 `Middleware` 链实现
3. **独立可测**：每个组件可脱离 GUI 和网络在控制台测试
4. **trait 驱动扩展**：新增协议实现 `ProtocolHandler` trait，无需修改核心

### 2.2 分层架构

```
┌─────────────────────────────────────────────────────────────┐
│                   Application Layer                          │
│  app/qianlier (GPUI): ProxyService → Service → UI           │
│                  ↓ consumes traits                          │
├─────────────────────────────────────────────────────────────┤
│                   Public API Layer                           │
│  proxy::ProxyEngine     — 创建/启动/停止代理（对外唯一入口）  │
│  proxy::config          — ProxyConfig (不依赖 Hyper)         │
│  proxy::types           — 协议无关的请求/响应/记录类型        │
├─────────────────────────────────────────────────────────────┤
│                   Core Pipeline Layer                        │
│  pipeline::Pipeline     — 中间件链编排                        │
│  pipeline::Middleware   — trait: 处理 Request→Response        │
│  Built-in middleware:                                         │
│    LoggingMiddleware    — 请求日志                            │
│    MetricsMiddleware    — 连接/字节计数                        │
│    FilterMiddleware     — URL/Host 过滤                       │
│    RewriteMiddleware    — 请求/响应重写                        │
│    ThrottleMiddleware   — 限速                                 │
│    DnsSpoofMiddleware   — DNS 欺骗                            │
│    RecordMiddleware     — 流量记录和持久化                     │
│    BodyCaptureMiddleware — Body 捕获                          │
│    BreakpointMiddleware — 断点调试                             │
├─────────────────────────────────────────────────────────────┤
│                   Protocol Layer                             │
│  protocol::ProtocolHandler trait: accept()→handle()→forward() │
│  protocol::http1::Http1Handler    — HTTP/1.1 直连转发         │
│  protocol::http2::Http2Handler    — HTTP/2 多路复用转发        │
│  protocol::https::ConnectHandler  — CONNECT MITM 隧道         │
│  protocol::http3::Http3Handler    — HTTP/3 QUIC 转发          │
│  protocol::websocket::WsHandler   — WebSocket 升级            │
├─────────────────────────────────────────────────────────────┤
│                   Transport Layer                            │
│  transport::Connector        — trait: 建立上游连接             │
│  transport::TlsConnector     — TLS 客户端（平台验证器）        │
│  transport::TcpConnector     — 裸 TCP 连接                    │
│  transport::QuicConnector    — QUIC/UDP 连接                  │
│  transport::Listener         — 服务器监听器管理层              │
├─────────────────────────────────────────────────────────────┤
│                   Infrastructure                             │
│  storage::Storage    — SQLite 持久化                          │
│  metrics::Metrics    — 连接/字节计数器                         │
│  cert::CertAuthority — CA 证书管理                            │
│  error::ProxyError   — 统一错误类型                            │
│  record::TrafficRecord — 流量记录数据结构                      │
```

### 2.3 Crate 结构

```
crates/proxy/src/
├── lib.rs                  # Crate 入口，重导出 public API
│
├── engine.rs               # ProxyEngine: 唯一的公开入口
│
├── config.rs               # ProxyConfig, ProxyConfigBuilder（保持）
│
├── types/                   # 协议无关的基础类型
│   ├── mod.rs
│   ├── request.rs           # ProxyRequest (不依赖 Hyper)
│   ├── response.rs          # ProxyResponse
│   ├── body.rs              # ProxyBody (与 BodyContent 统一)
│   ├── record.rs            # TrafficRecord (从 record.rs 迁移)
│   └── version.rs           # ProtocolVersion 枚举
│
├── pipeline/                # 中间件管道
│   ├── mod.rs
│   ├── middleware.rs        # Middleware trait
│   ├── pipeline.rs          # Pipeline: 编排 Middleware 链
│   └── builtin/             # 内置中间件实现
│       ├── mod.rs
│       ├── logging.rs
│       ├── metrics.rs
│       ├── filter.rs
│       ├── rewrite.rs
│       ├── throttle.rs
│       ├── dns_spoof.rs
│       ├── record.rs        # 流量记录中间件
│       ├── body_capture.rs
│       └── breakpoint.rs
│
├── protocol/                # 协议处理器
│   ├── mod.rs
│   ├── handler.rs           # ProtocolHandler trait
│   ├── registry.rs          # ProtocolRegistry: 动态协议注册
│   ├── http1.rs             # HTTP/1.1 处理器
│   ├── http2.rs             # HTTP/2 处理器
│   ├── connect.rs           # CONNECT MITM 处理器 (原 tunnel.rs)
│   ├── http3.rs             # HTTP/3 处理器 (原 h3_server.rs)
│   └── websocket.rs         # WebSocket 处理器
│
├── transport/               # 传输层
│   ├── mod.rs
│   ├── connector.rs         # UpstreamConnector trait
│   ├── tcp.rs               # TCP 连接器
│   ├── tls.rs               # TLS 连接器 (平台验证)
│   ├── quic.rs              # QUIC/UDP 连接器
│   └── listener.rs          # 服务器监听器管理 (原 server.rs)
│
├── middleware/               # 中间件辅助模块（保持原有功能）
│   ├── mod.rs               # re-exports
│   ├── cache.rs             # 响应缓存
│   ├── cookie.rs            # Cookie 解析
│   ├── form_data.rs         # 表单解析
│   ├── har.rs               # HAR 导入导出
│   ├── load_balance.rs      # 负载均衡
│   ├── map.rs               # URL 映射
│   ├── no_cache.rs          # 缓存控制
│   ├── repeat.rs            # 请求重放
│   ├── reverse_proxy.rs     # 反向代理
│   └── waterfall.rs         # 瀑布图
│
├── infra/                    # 基础设施
│   ├── mod.rs
│   ├── storage.rs           # SQLite 持久化
│   ├── metrics.rs           # 原子计数器
│   ├── cert.rs              # CA 证书管理
│   │   └── cert_cache.rs    # 证书缓存
│   ├── constants.rs         # 全局常量
│   └── executor.rs          # 执行器适配
│
├── error.rs                 # ProxyError, ProxyResult
│
├── query.rs                 # 查询系统 (TrafficQuery, TrafficQueryBuilder)
│
├── filter_model.rs          # 客户端过滤模型
│
└── mock.rs                  # Mock 数据（用于开发和测试）
```

### 2.4 关键 Trait 设计

```rust
// ── 核心 Middleware trait ──
#[async_trait]
pub trait Middleware: Send + Sync {
    /// 处理请求，返回响应。可调用 next 继续管道。
    async fn handle(
        &self,
        req: ProxyRequest,
        ctx: &mut RequestContext,
        next: &(dyn Middleware + 'static),
    ) -> ProxyResult<ProxyResponse>;

    /// 中间件名称（用于日志/调试）
    fn name(&self) -> &'static str;
}

// ── 协议处理器 trait ──
#[async_trait]
pub trait ProtocolHandler: Send + Sync {
    /// 检查是否能处理此请求
    fn accepts(&self, req: &ProxyRequest) -> bool;

    /// 处理请求，返回响应
    async fn handle(
        &self,
        req: ProxyRequest,
        pipeline: &Pipeline,
        connector: &dyn UpstreamConnector,
    ) -> ProxyResult<ProxyResponse>;

    /// 协议名称
    fn protocol_name(&self) -> &'static str;

    /// 此协议的默认端口
    fn default_port(&self) -> u16;
}

// ── 上游连接器 trait ──
#[async_trait]
pub trait UpstreamConnector: Send + Sync {
    /// 连接到上游并返回双向流
    async fn connect(
        &self,
        target: &TargetAddr,
    ) -> ProxyResult<Box<dyn UpstreamStream>>;

    /// 连接器名称
    fn name(&self) -> &'static str;
}

// ── 上游双向流 trait ──
#[async_trait]
pub trait UpstreamStream: Send + Unpin {
    async fn read(&mut self, buf: &mut [u8]) -> ProxyResult<usize>;
    async fn write(&mut self, buf: &[u8]) -> ProxyResult<usize>;
    async fn shutdown(&mut self) -> ProxyResult<()>;
}

// ── 请求上下文 ──
pub struct RequestContext {
    pub request_id: Uuid,
    pub client_addr: SocketAddr,
    pub server_addr: SocketAddr,
    pub start_time: Instant,
    pub tls_enabled: bool,
    pub metadata: HashMap<String, String>,
}
```

### 2.5 Pipeline 编排

```rust
pub struct Pipeline {
    middlewares: Vec<Box<dyn Middleware>>,
}

impl Pipeline {
    pub fn new() -> Self { Self { middlewares: vec![] } }

    pub fn add<M: Middleware + 'static>(mut self, m: M) -> Self {
        self.middlewares.push(Box::new(m));
        self
    }

    pub async fn execute(
        &self,
        req: ProxyRequest,
        ctx: &mut RequestContext,
    ) -> ProxyResult<ProxyResponse> {
        // 递归调用：每个中间件收到请求和 "next" 闭包
        self.call_next(0, req, ctx).await
    }

    async fn call_next(
        &self,
        index: usize,
        req: ProxyRequest,
        ctx: &mut RequestContext,
    ) -> ProxyResult<ProxyResponse> {
        if index >= self.middlewares.len() {
            return Err(ProxyError::NoHandler);
        }
        let next = self.middlewares[index].as_ref();
        // 递归：next_handler 是 index+1 开始的管道
        // 这里使用一个小技巧：用一个栈上结构体实现 "剩余管道"
        let remaining = RemainingPipeline { middlewares: &self.middlewares, index };
        next.handle(req, ctx, &remaining).await
    }
}
```

### 2.6 协议注册机制

```rust
pub struct ProtocolRegistry {
    handlers: Vec<Box<dyn ProtocolHandler>>,
}

impl ProtocolRegistry {
    pub fn new() -> Self { Self { handlers: vec![] } }

    pub fn register<H: ProtocolHandler + 'static>(mut self, handler: H) -> Self {
        self.handlers.push(Box::new(handler));
        self
    }

    pub fn find(&self, req: &ProxyRequest) -> Option<&dyn ProtocolHandler> {
        self.handlers.iter().find(|h| h.accepts(req)).map(|h| h.as_ref())
    }
}
```

### 2.7 ProxyEngine — 唯一公开入口

```rust
pub struct ProxyEngine {
    config: ProxyConfig,
    registry: ProtocolRegistry,
    pipeline: Pipeline,
    connector: Box<dyn UpstreamConnector>,
    storage: Arc<TrafficStorage>,
    cert_auth: Option<Arc<CertAuthority>>,
    metrics: Arc<Metrics>,
}

impl ProxyEngine {
    /// 使用 builder 模式构建
    pub fn builder() -> ProxyEngineBuilder { ... }

    /// 启动引擎，返回 Receiver<TrafficRecord>
    pub async fn start(&self) -> ProxyResult<mpsc::UnboundedReceiver<TrafficRecord>> { ... }

    /// 优雅关闭
    pub async fn shutdown(&self) { ... }
}

pub struct ProxyEngineBuilder {
    config: ProxyConfig,
    registry: ProtocolRegistry,
    pipeline: Pipeline,
    // ... 每个都有默认值
}

impl ProxyEngineBuilder {
    pub fn with_config(mut self, config: ProxyConfig) -> Self { ... }
    pub fn with_protocol<H: ProtocolHandler + 'static>(mut self, handler: H) -> Self { ... }
    pub fn with_middleware<M: Middleware + 'static>(mut self, mw: M) -> Self { ... }
    pub fn with_connector<C: UpstreamConnector + 'static>(mut self, c: C) -> Self { ... }
    pub fn with_storage(mut self, storage: TrafficStorage) -> Self { ... }
    pub fn with_cert_authority(mut self, ca: CertAuthority) -> Self { ... }
    pub fn build(self) -> ProxyEngine { ... }
}
```

### 2.8 协议无关类型 (types/)

```rust
// 不依赖 Hyper 的请求类型
pub struct ProxyRequest {
    pub method: String,
    pub uri: String,
    pub scheme: Option<String>,
    pub host: Option<String>,
    pub path: String,
    pub query: Option<String>,
    pub headers: HashMap<String, Vec<String>>,
    pub body: Option<ProxyBody>,
    pub version: ProtocolVersion,
    pub is_connect: bool,
}

// 协议版本枚举
pub enum ProtocolVersion {
    Http10,
    Http11,
    Http2,
    Http3,
    Unknown(String),
}

// 不依赖 Hyper 的响应类型
pub struct ProxyResponse {
    pub status_code: u16,
    pub status_text: String,
    pub headers: HashMap<String, Vec<String>>,
    pub body: Option<ProxyBody>,
}

// 统一 Body 类型（替代 BodyContent）
pub enum ProxyBody {
    Text(String),
    Binary(Vec<u8>),
    Base64(String),
    Stream(Box<dyn BodyStream>),
    Empty,
}
```

---

## 三、与 Hyper 的解耦策略

### 3.1 Hyper ↔ ProxyRequest 转换层

在 `protocol/http1.rs` 和 `protocol/http2.rs` 内部使用 Hyper 类型进行网络 I/O，但通过 adapter 函数转换为 `ProxyRequest`/`ProxyResponse`：

```rust
// protocol/http1.rs 内部
fn hyper_request_to_proxy(req: hyper::Request<Incoming>) -> ProxyRequest { ... }
fn proxy_response_to_hyper(resp: ProxyResponse) -> hyper::Response<BoxBody> { ... }
```

Hyper 类型**不出现在** `ProxyRequest`、`Middleware` trait、`ProtocolHandler` trait 的公开 API 中。

### 3.2 上游转发通过 UpstreamConnector

```rust
// transport/tcp.rs — TCP 连接器
impl UpstreamConnector for TcpConnector { ... }

// transport/tls.rs — TLS 连接器（包装 TCP）
impl UpstreamConnector for TlsConnector { ... }

// transport/quic.rs — QUIC 连接器
impl UpstreamConnector for QuicConnector { ... }
```

协议处理器通过 `UpstreamConnector` 发起上游连接，不直接使用 Hyper Client 或 `tokio_rustls::TlsConnector`。

---

## 四、可测试性设计

### 4.1 单元测试架构

```rust
// 测试中间件管线
#[tokio::test]
async fn test_filter_middleware_blocks_blocked_host() {
    let pipeline = Pipeline::new()
        .add(LoggingMiddleware::new())
        .add(FilterMiddleware::new(filter_config))
        .add(RecordMiddleware::new(storage));

    let req = ProxyRequest::get("https://blocked.example.com/api");
    let mut ctx = RequestContext::new_test();

    let result = pipeline.execute(req, &mut ctx).await;
    assert!(result.is_err());
    assert_eq!(result.unwrap_err().status_code(), 403);
}

// 测试协议路由
#[tokio::test]
async fn test_connect_handler_accepts_connect_requests() {
    let handler = ConnectHandler::new(cert_cache);
    let req = ProxyRequest::connect("example.com:443");
    assert!(handler.accepts(&req));
}

// 测试上游连接器
#[tokio::test]
async fn test_tcp_connector_connects_to_real_server() {
    let connector = TcpConnector::new();
    let target = TargetAddr::new("httpbin.org", 80);
    let mut stream = connector.connect(&target).await.unwrap();
    // 验证连接成功
}

// 测试 ProxyEngine 集成
#[tokio::test]
async fn test_proxy_engine_full_pipeline() {
    let engine = ProxyEngine::builder()
        .with_config(ProxyConfig::test_default())
        .with_protocol(Http1Handler::new())
        .with_middleware(LoggingMiddleware::new())
        .with_middleware(RecordMiddleware::new(memory_storage))
        .build();

    let mut rx = engine.start().await.unwrap();

    // 通过 engine 的监听端口发送 HTTP 请求
    let resp = reqwest::get("http://127.0.0.1:9090/test").await.unwrap();
    assert_eq!(resp.status(), 200);

    // 验证流量记录
    let record = rx.recv().await.unwrap();
    assert_eq!(record.request.method, "GET");
}
```

### 4.2 Mock 支持

```rust
// Mock 连接器（用于测试，不建立真实网络连接）
struct MockConnector {
    responses: HashMap<String, ProxyResponse>,
}

#[async_trait]
impl UpstreamConnector for MockConnector {
    async fn connect(&self, target: &TargetAddr) -> ... {
        let resp = self.responses.get(&target.to_string()).unwrap().clone();
        Ok(Box::new(MockStream::from_response(resp)))
    }
}
```

---

## 五、重构执行计划

### Phase 1：基础设施层（不改变现有行为）

| Step | 任务 | 文件 | 验证 |
|------|------|------|------|
| 1.1 | 创建 `types/` 目录，定义 `ProxyRequest`/`ProxyResponse`/`ProxyBody`/`ProtocolVersion` | `types/*.rs` | 编译通过，类型独立于 Hyper |
| 1.2 | 创建 `transport/connector.rs`，定义 `UpstreamConnector` / `UpstreamStream` trait | `transport/connector.rs` | trait 编译通过 |
| 1.3 | 创建 `pipeline/middleware.rs`，定义 `Middleware` trait + `RequestContext` | `pipeline/*.rs` | trait 编译通过 |
| 1.4 | 创建 `protocol/handler.rs`，定义 `ProtocolHandler` trait + `ProtocolRegistry` | `protocol/handler.rs`, `registry.rs` | trait 编译通过 |
| 1.5 | 迁移 `error.rs` 到新位置（保持内容不变） | `error.rs` | 现有引用无变化 |
| 1.6 | 提取 `is_hop_by_hop_header` 到 `infra/constants.rs` | `infra/constants.rs` | 消除重复定义 |
| 1.7 | **编译验证**：`cargo build` 零错误 | — | — |

### Phase 2：传输层重构

| Step | 任务 | 文件 | 验证 |
|------|------|------|------|
| 2.1 | 实现 `TcpConnector` (实现 `UpstreamConnector`) | `transport/tcp.rs` | 单元测试：连接 httpbin.org:80 |
| 2.2 | 实现 `TlsConnector` (包装 TcpConnector + rustls) | `transport/tls.rs` | 单元测试：连接 https://httpbin.org |
| 2.3 | 从 `server.rs` 提取监听器管理层 → `transport/listener.rs` | `transport/listener.rs` | 保留现有 `spawn_listener` 逻辑 |
| 2.4 | 从 `h3_server.rs` 提取 QUIC 连接器 | `transport/quic.rs` | H3 连接测试 |

### Phase 3：协议层重构

| Step | 任务 | 文件 | 验证 |
|------|------|------|------|
| 3.1 | 实现 `Http1Handler`：接受 proxy HTTP 请求 → Hyper → 转发 | `protocol/http1.rs` | HTTP 透明代理功能不变 |
| 3.2 | 实现 `ConnectHandler`：CONNECT MITM（从 tunnel.rs 迁移） | `protocol/connect.rs` | HTTPS MITM 功能不变 |
| 3.3 | 实现 `Http2Handler`：H2 多路复用 | `protocol/http2.rs` | HTTP/2 转发不变 |
| 3.4 | 实现 `Http3Handler`：H3 QUIC（从 h3_server.rs 迁移） | `protocol/http3.rs` | H3 功能不变 |
| 3.5 | `ProtocolRegistry` 注册所有 handler | `protocol/registry.rs` | 路由测试：CONNECT→ConnectHandler, H2→Http2Handler |

### Phase 4：中间件管线重构

| Step | 任务 | 文件 | 验证 |
|------|------|------|------|
| 4.1 | 实现 `LoggingMiddleware` | `pipeline/builtin/logging.rs` | 日志输出正确 |
| 4.2 | 实现 `MetricsMiddleware`（从 metrics.rs 迁移计数器逻辑） | `pipeline/builtin/metrics.rs` | 连接/字节计数正确 |
| 4.3 | 实现 `FilterMiddleware`（从 filter.rs 迁移） | `pipeline/builtin/filter.rs` | 黑白名单过滤正确 |
| 4.4 | 实现 `RewriteMiddleware`（从 rewrite.rs 迁移） | `pipeline/builtin/rewrite.rs` | 重写规则匹配正确 |
| 4.5 | 实现 `ThrottleMiddleware`（从 throttle.rs 迁移） | `pipeline/builtin/throttle.rs` | 限速生效 |
| 4.6 | 实现 `RecordMiddleware`（流量记录和持久化） | `pipeline/builtin/record.rs` | TrafficRecord 正确生成 |
| 4.7 | 实现 `BodyCaptureMiddleware`（从 handler.rs 提取 body 捕获） | `pipeline/builtin/body_capture.rs` | Body 捕获截断正确 |
| 4.8 | 实现 `BreakpointMiddleware`（断点调试） | `pipeline/builtin/breakpoint.rs` | 断点触发正确 |
| 4.9 | 实现 `DnsSpoofMiddleware`（DNS 欺骗） | `pipeline/builtin/dns_spoof.rs` | DNS 欺骗正确 |

### Phase 5：ProxyEngine 组装

| Step | 任务 | 文件 | 验证 |
|------|------|------|------|
| 5.1 | 实现 `ProxyEngineBuilder` | `engine.rs` | Builder 构建正确 |
| 5.2 | 实现 `ProxyEngine::start()` — 组装 pipeline + registry + listener → 统一启动 | `engine.rs` | 集成测试：启动引擎 → curl 请求 → 获得响应 |
| 5.3 | 实现 `ProxyEngine::shutdown()` — 优雅关闭所有 listener | `engine.rs` | 集成测试：启动→请求→关闭→端口释放 |
| 5.4 | 删除旧 `handler.rs`，删除旧 `server.rs` | — | 编译通过 |

### Phase 6：App 层适配

| Step | 任务 | 文件 | 验证 |
|------|------|------|------|
| 6.1 | 更新 `ProxyService` 使用新 `ProxyEngine` | `app/qianlier/src/service/proxy.rs` | 代理功能不变 |
| 6.2 | 更新 `TrafficStore` 适配新 `TrafficRecord` 结构 | `app/qianlier/src/model/traffic.rs` | 流量记录不变 |
| 6.3 | 端到端验证：启动 App → Start 代理 → curl 测试 → UI 显示记录 | — | 全链路通过 |

### Phase 7：测试覆盖

| Step | 任务 | 验证 |
|------|------|------|
| 7.1 | 每个 Middleware 的单元测试 | `cargo test --lib` 全部通过 |
| 7.2 | 每个 ProtocolHandler 的单元测试 | `cargo test --lib` 全部通过 |
| 7.3 | Transport 连接器集成测试 | 连接真实服务器验证 |
| 7.4 | ProxyEngine 集成测试（HTTP + HTTPS + CONNECT） | `./scripts/verify_proxy.sh` 全部 PASS |
| 7.5 | CLI 可独立运行测试 | `cargo test -p proxy` 不依赖 GUI |

---

## 六、迁移策略

### 6.1 渐进式迁移

- 每个 Phase 完成后立即 `cargo build` + 运行测试
- 旧代码与 new trait 并存直到 Phase 5 的 cut-over
- 使用 `#[allow(dead_code)]` 标记迁移中的中间状态

### 6.2 向后兼容

- `TrafficRecord` / `BodyRecord` / `BodyContent` 等公共数据结构**保持序列化格式不变**
- `ProxyConfig` 保持字段名不变
- App 层的 `ProxyService` 在 Phase 6 才切换，此前不受影响

### 6.3 风险缓解

- 每个 Phase 都是可独立验证的增量
- Phase 3 前协议处理行为不变
- Phase 6 前的所有旧 `handler.rs` / `server.rs` 代码保持可用

---

## 七、验证检查清单

### Phase 1-2 验证

- [ ] `cargo build -p proxy` 零错误
- [ ] 所有新 trait 编译通过
- [ ] `TcpConnector` 可成功连接 httpbin.org:80
- [ ] `TlsConnector` 可成功连接 https://httpbin.org

### Phase 3-4 验证

- [ ] HTTP 透明代理：`curl -x http://127.0.0.1:8080 http://httpbin.org/get` → 200
- [ ] HTTPS CONNECT：`curl -x http://127.0.0.1:8080 --proxy-insecure https://httpbin.org/get` → 200
- [ ] 中间件链执行顺序正确（日志记录验证）
- [ ] 限速中间件生效（大文件下载速度受限）

### Phase 5-6 验证

- [ ] `ProxyEngine::start()` 启动后端口监听
- [ ] `ProxyEngine::shutdown()` 后端口释放
- [ ] App UI 中 Start/Stop 代理功能不变
- [ ] 流量记录在 UI 中正确显示

### Phase 7 验证

- [ ] `./scripts/verify_proxy.sh` Level 1-5 全部 PASS
- [ ] `cargo test -p proxy` 所有测试通过
- [ ] `cargo clippy -p proxy` 无新增 warning
