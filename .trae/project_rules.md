# Qianlier 项目规则（AI Code 上下文）

> **用途**：此文件为 AI 编码助手提供项目全局上下文。修改代码前请先阅读此文件。
> **更新策略**：每次架构变更或新增模块时同步更新此文件。

---

## 1. 验证命令

修改代码后，必须按顺序运行以下验证：

```bash
cargo check --workspace                    # 编译检查
cargo clippy --workspace -- -D warnings    # Lint 检查
cargo fmt --all -- --check                 # 格式检查
cargo test --workspace                     # 全量测试
```

## 2. 项目架构

```
┌──────────────────────────────────────────────────────┐
│  main.rs                                             │
│  └→ Qianlier::init() → TaskExecutor::run_all()       │
│       ├→ gpui_component / logger / themes / settings │
│       ├→ AppState / Service / ProxyService           │
│       └→ app_menus / key_bindings                    │
│  └→ create_new_window_with_size()                    │
│       └→ Home（主页面）                                │
│            ├── AppTitleBar  ←→  连接/断开/关闭事件    │
│            ├── SessionPanel ←→  流量会话列表          │
│            ├── ContentPanel ←→  详情（Overview/Payload│
│            └── StatusBar    ←→  状态信息              │
└──────────────────────────────────────────────────────┘
```

## 3. 目录职责与依赖方向

```
app/qianlier/src/
├── ui/          UI 层：仅负责渲染 + 事件转发，不写业务逻辑
│   ├── content/     内容面板（OverviewTab, PayloadTab）
│   ├── settings/    设置页面（General, Proxy, Update, About）
│   └── *.rs         窗口级组件
├── service/     服务层：业务逻辑、网络 I/O、状态管理
│   ├── proxy/       ProxyService（代理启停 + 流量中转）
│   └── *.rs         核心服务
├── model/       数据模型：纯数据结构，不依赖 gpui
│   └── session.rs   Session, Host 等
├── boot_tasks.rs   启动任务 DAG 编排
└── lib.rs          应用入口（init, 窗口创建）

crates/
├── proxy/       代理核心库：server, handler, forwarder, storage, record
├── settings/    设置管理：DaoSettings 持久化
├── task_graph/  启动任务 DAG 调度器
└── ...          其他通用库

依赖方向：ui → service → model
         ui → crates/proxy (仅读 TrafficRecord 等数据结构)
         禁止反向依赖！
```

## 4. 核心数据流

```
用户点击 Connect
  → Home 接收 TitleBarEvent::Connect
    → Service::connect()
      → ProxyService::start(daoSettings)
        → tokio Runtime 启动 ProxyServer
          → TrafficRecord → mpsc::UnboundedSender
            → SessionPanel::start_traffic_receiver() 拉取
              → SessionPanelEvent::Selected
                → ContentPanel::set_session() 展示详情
```

## 5. 关键设计模式

### 5.1 启动任务 DAG
- 使用 `define_boot_task!` 宏在 [boot_tasks.rs](file:///app/qianlier/src/boot_tasks.rs) 注册任务
- 通过 `inventory` crate 自动收集，`TaskGraph` 拓扑排序执行
- 添加新初始化逻辑 → 在 boot_tasks.rs 中新增 task

### 5.2 观察者持久化
- `DaoSettings::init()` 设置全局 + `cx.observe_global` 自动保存到 JSON
- 类似 Theme 模式：修改即持久化
- 文件路径：`paths::config_dir()/dao_settings.json`

### 5.3 事件驱动通信
```rust
// 发射方
impl EventEmitter<SessionPanelEvent> for SessionPanel {}
cx.emit(SessionPanelEvent::Selected(session.clone()));

// 订阅方（在 Home::new 中）
let subscription = cx.subscribe(&session_panel, |this, emitter, event, cx| { ... });
self._subscriptions.push(subscription); // 生命周期随 Home 管理
```

### 5.4 ProxyService 流量管道
- `ProxyService` 持有 `tokio::runtime::Runtime` 的 `Arc`
- 启动时 `runtime.spawn` 代理服务器，通过 `mpsc::unbounded_channel` 推送流量
- `take_traffic_receiver()` 是一次性取走 receiver（只能调用一次）
- 停止时通过 `CancellationToken` 优雅关闭

## 6. 编码约定

### 6.1 错误处理
```rust
// ✅ 推荐
thing.do_work().log_err();                    // 记录但不传播
let val = thing.try_get().context("why")?;    // 传播 + 上下文
thing.update(cx, |this, cx| { ... }).ok();    // GPUI update 失败忽略

// ❌ 禁止
let val = thing.unwrap();                     // panic 风险
let val = thing.expect("msg");                // 生产代码禁止
let _ = fallible_operation();                 // 静默丢弃错误
```

### 6.2 GPUI 模式
```rust
// 新建 Entity（在 App 上）
cx.new(|cx| MyStruct::new(window, cx))

// 更新 Entity（在 Context<T> 上）
this.other_entity.update(cx, |other, cx| { ... });

// 异步任务
cx.spawn(async move |this, cx| {
    let result = cx.background_spawn(async move { ... }).await;
    this.update(cx, |this, cx| { ... }).ok();
}).detach();

// 订阅事件
let sub = cx.subscribe(&entity, |this, emitter, event, cx| { ... });
self._subscriptions.push(sub);
```

### 6.3 命名约定
| 类型 | 格式 | 示例 |
|------|------|------|
| 模块/文件 | snake_case | `session_list_panel.rs` |
| 结构体/枚举 | CamelCase | `SessionPanel`, `SessionPanelEvent` |
| 函数/方法 | snake_case | `start_traffic_receiver()` |
| 常量 | SCREAMING_SNAKE_CASE | `MAX_SESSIONS` |
| 泛型 | 单字母大写 | `T`, `U` |

### 6.4 Import 顺序
```rust
use std::...;           // 标准库
use external_crate::...; // 外部 crate
use crate::...;          // 当前 crate
use super::...;          // 父模块
use self::...;           // 当前模块
```

## 7. 反模式（严禁出现）

| 反模式 | 说明 |
|--------|------|
| UI 层调用 tokio::spawn | 应通过 Service 层管理异步任务 |
| 在 Entity update 闭包中再次 update 同一 Entity | 会导致 panic |
| 使用已废弃类型 | Model<T>/View<T>/AppContext/ModelContext<T>/WindowContext |
| 硬编码敏感信息 | 密钥、密码、Token 不得直接出现在代码中 |
| 新文件使用 mod.rs | 直接用模块名.rs（如 `proxy.rs` 而非 `proxy/mod.rs`） |
| 忽略 clippy warning | `#[allow(...)]` 仅在有充分理由时使用 |

## 8. 待整合/待清理

| 项目 | 状态 |
|------|------|
| `rpxy-lib/` | 参考代理库，功能待整合到 `crates/proxy` |
| `app/qianlier/src/state.rs` | 空文件，需确认是否删除或填充 |
| `main.rs` 中的注释代码块 | 测试占位，清理或实现 |
| `status_bar.rs` 硬编码 URL | 替换为真实状态数据 |

## 9. 外部参考

| 文档 | 内容 |
|------|------|
| [.trae/rust-best-practices.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/rust-best-practices.md) | Rust 编码最佳实践 |
| [.trae/gpui-framework-rules.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/gpui-framework-rules.md) | GPUI 框架使用规则 |
| [.trae/engineering-specs.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/engineering-specs.md) | 工程规范 |
| [.rules](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.rules) | Rust + GPUI 编码指南（IDE 自动加载） |
| [.trae/config.yaml](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/config.yaml) | Trae 主配置 |
| [.trae/CHANGELOG.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/CHANGELOG.md) | 迭代变更记录 |
| [.trae/ROADMAP.md](file:///Users/xiaocy/Documents/fancy2110/Qianlier/.trae/ROADMAP.md) | 产品交付路线图 |
