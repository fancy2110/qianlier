# Qianlier 项目规则（AI Code 上下文）

> **用途**：此文件为 AI 编码助手提供项目全局上下文。修改代码前请先阅读此文件。
> **技能优先**：编写 GPUI 代码前必须先调用 `Skill("gpui")` 和 `Skill("gpui-component")`。编写异步代码前调用 `Skill("gpui")` 并参考 `references/async.md`。

---

## 1. 必须调用的 Skills

| 场景 | 调用 |
|------|------|
| 任何 GPUI UI 代码（Entity/Render/Focusable/EventEmitter/styling） | `Skill("gpui")` |
| 使用 Button/Input/TabBar/List/Tree/Switch/Select 等组件 | `Skill("gpui-component")` |
| 异步任务（`cx.spawn`、`tokio::spawn`） | 参考 gpui skill 的 `references/async.md` |
| 自定义 Element trait 实现 | 参考 gpui skill 的 `references/element.md` |
| 网络协议、HTTP/HTTPS 代理逻辑 | `Skill("network")` |

## 2. 验证命令

```bash
cargo build                                  # 快速编译检查（优先使用）
cargo check --workspace                      # 完整编译检查
./script/clippy                              # Lint 检查（项目专用脚本）
cargo fmt --all -- --check                   # 格式检查
cargo test --workspace                       # 全量测试
```

## 3. 项目架构（当前实现）

```
app/qianlier/src/
├── main.rs              # 入口：Application::new() → Qianlier::init() → create_new_window
├── lib.rs               # AppState, window creation, init()
├── boot_tasks.rs        # 启动 DAG：gpui_component → themes/settings → Service/TrafficStore
├── home.rs              # 主布局：TitleBar → ToolBar → h_resizable(TrafficPanel | ContentPanel) → StatusBar
├── title_bar.rs         # 精简标题栏（仅标题 + 设置齿轮）
├── themes.rs            # 主题管理
├── config.rs            # 应用配置
├── log.rs               # 日志初始化
│
├── model/
│   ├── mod.rs           # Host 等公共类型
│   ├── traffic.rs       # TrafficRecord 枚举（Pcap/Proxy/Vpn）+ TrafficStore 全局状态
│   └── traffic_store.rs # re-export
│
├── service/
│   ├── mod.rs           # Service 全局单例：管理 NetAgent 生命周期、broadcast 转发
│   ├── agent.rs         # NetAgent trait（start/stop/subscribe/observe_devices）
│   ├── agent_registry.rs # inventory + define_agent! 插件注册
│   ├── proxy.rs         # ProxyService：HTTP/HTTPS 代理生命周期
│   ├── pcap.rs          # PcapService：实时/离线抓包
│   ├── vpn.rs           # VpnService（占位）
│   ├── device.rs        # PcapDevice/ProxyDevice/VpnDevice + DeviceInfo + DeviceEvent
│   ├── capture_context.rs / capture_source.rs / filter.rs / traffic.rs
│
├── ui/
│   ├── mod.rs
│   ├── toolbar.rs       # ToolBar：代理指示器、Start/Pause/Clear、模式选择、搜索框
│   ├── session_list_panel.rs # TrafficPanel：List/Tree 双视图、过滤芯片、上下文菜单
│   ├── session_list.rs  # TrafficList（ListItem delegate）
│   ├── session_item.rs  # TrafficItem（RenderOnce 单条记录）
│   ├── status_bar.rs    # StatusBar：运行圆点、代理地址、请求计数、流量
│   ├── device_list.rs   # ModePanel（设备/过滤选择器，当前未使用）
│   ├── dns_spoof_panel.rs
│   ├── settings/        # 设置页面（about/general/proxy/update）
│   ├── settings_window.rs
│   ├── content/
│   │   ├── mod.rs       # ContentPanel：8 Tab 管理（Overview/Request/Response/Headers/Cookies/SSL/Timing/Notes）
│   │   ├── overview_tab.rs    # OverviewPanel：双列网格 + 时序柱状图
│   │   ├── request_tab.rs     # RequestTab：请求 Body 查看（Auto/Raw/Hex + WebView）
│   │   ├── response_tab.rs    # ResponseTab：响应 Body 查看（Auto/Raw/Hex + WebView）
│   │   ├── summary_tab.rs     # SummaryPanel（Headers Tab）
│   │   ├── ssl_tab.rs         # SslPanel
│   │   ├── cookie_tab.rs      # CookiePanel
│   │   ├── notes_tab.rs       # NotesPanel
│   │   ├── chart_tab.rs       # ChartPanel（Timing Tab）
│   │   ├── content_viewer.rs  # ContentViewer：检测/格式化/渲染引擎
│   │   └── http_request_content.rs  # 已删除
│   └── indicator.rs
│
└── util/
    ├── mod.rs
    └── clipboard.rs     # copy_url / copy_as_curl

crates/proxy/src/         # 代理核心库（34 个模块）
├── server.rs             # ProxyServer：HTTP/HTTPS 服务器
├── handler.rs            # HttpMessageHandler：请求管线（断点→重写→DNS→转发→限速→捕获）
├── record.rs             # TrafficRecord/RequestRecord/ResponseRecord/BodyRecord/BodyContent
├── storage.rs            # SQLite 持久化
├── body.rs               # RequestBody/ResponseBody/CapturedBody
├── metrics.rs            # 全局原子计数器（ACTIVE_CONNECTIONS/BYTES_UPLOADED/BYTES_DOWNLOADED）
├── ca.rs / cache.rs / config.rs / constants.rs / cookie.rs
├── dns_spoof.rs / error.rs / executor.rs / filter.rs
├── forwarder.rs / h3_server.rs / har.rs / load_balance.rs
├── mock.rs / persistence.rs / query.rs / repeat.rs
├── reverse_proxy.rs / rewrite.rs / throttle.rs / tunnel.rs / waterfall.rs

依赖方向：ui → service → model
          ui → crates/proxy（仅读 TrafficRecord/BodyContent 等数据结构）
          service → crates/proxy（启动代理运行时）
          禁止反向依赖！
```

## 4. 核心数据流

```
ToolBar Start → Service::connect(cx)
  → ProxyService::start(daoSettings)
    → tokio Runtime 启动 ProxyServer
      → proxy::handler 管线处理 → TrafficRecord
        → mpsc::UnboundedSender → proxy::storage（SQLite 持久化）
        → broadcast::Sender → Service 桥接
          → TrafficPanel::cx.spawn 异步消费 → TrafficStore::add_traffic_record()
            → cx.observe_global::<TrafficStore> → TrafficPanel 重绘
              → TrafficPanelEvent::Selected(Rc<TrafficRecord>)
                → Home 订阅 → ContentPanel::set_record() → 8 个 Tab 面板
```

## 5. 关键设计模式

### 5.1 GPUI 核心 API（gpui v0.2.2）
```rust
// Entity 新建
cx.new(|cx| MyStruct::new(window, cx))

// Entity 更新（在 Context<T> 上，不要在同一 Entity 的 update 闭包中再次 update 自己）
this.other_entity.update(cx, |other, cx| { ... });

// 异步任务
cx.spawn(async move |weak_self: gpui::WeakEntity<MyStruct>, cx: &mut gpui::AsyncApp| {
    this.update(cx, |this, cx| { ... }).ok();
})

// 全局状态
impl Global for MyGlobal {}
cx.set_global(MyGlobal::new());
let g = MyGlobal::global(cx);
let g = MyGlobal::global_mut(cx);

// 事件通信
#[derive(Debug, Clone)]
pub enum MyEvent { ... }
impl EventEmitter<MyEvent> for MyStruct {}
cx.emit(MyEvent::Selected(record));
let sub = cx.subscribe(&entity, |this, emitter, event: &MyEvent, cx| { ... });

// 全局观察
cx.observe_global::<TrafficStore>(|this: &mut MyStruct, cx| { ... });

// 聚焦
impl Focusable for MyStruct {
    fn focus_handle(&self, _: &App) -> FocusHandle { self.focus_handle.clone() }
}

// 渲染
impl Render for MyStruct {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement { ... }
}
```

### 5.2 启动任务 DAG
- 使用 `define_boot_task!` 宏在 [boot_tasks.rs](file://app/qianlier/src/boot_tasks.rs) 注册任务
- 通过 `inventory` crate 自动收集，`TaskGraph` 拓扑排序执行
- 添加新初始化逻辑 → 在 boot_tasks.rs 中新增 task

### 5.3 观察者持久化
- `DaoSettings::init()` 设置全局 + `cx.observe_global` 自动保存到 JSON
- 类似 Theme 模式：修改即持久化
- 文件路径：`paths::config_dir()/dao_settings.json`

### 5.4 窗口组合
```rust
// Home::render() 布局顺序
v_flex()
  .child(self.title_bar.clone())   // TitleBar（38px）
  .child(self.toolbar.clone())     // ToolBar（44px）
  .child(div().flex_1()            // 主内容区
    .child(h_resizable()
      .child(session_panel)        // 侧边栏（200-320px）
      .child(content_panel)))      // 详情面板
  .child(self.status_bar.clone())  // StatusBar（28px）
```

## 6. UI 组件规范（gpui_component v0.5.1）

| 用途 | 组件 | 关键 API |
|------|------|---------|
| 按钮 | `Button::new(id)` | `.small()` `.primary()` `.ghost()` `.on_click(cx.listener(...))` |
| 开关 | `Switch::new(id)` | `.checked(bool).on_click(...)` |
| Tab 栏 | `TabBar::new("segmented")` | `.segmented().selected_index().on_click().children(tabs)` |
| 列表项 | `ListItem::new(ix)` | `.w_full().px_3().child(...).on_click(...)` |
| 树 | `tree::tree(&tree_state, render_fn)` | `TreeItem::new(id, label).child(child)` |
| 树状态 | `TreeState::new(cx).items(items)` | `.set_items(items, cx)` |
| 图标 | `Icon::new(IconName::Globe)` | `.text_color(color)` |
| 分割面板 | `h_resizable("id").child(panel1).child(panel2)` | `resizable_panel().size().size_range()` |
| 标题栏 | `TitleBar::new().child(...)` | GPUI 原生窗口装饰 |

## 7. 编码约定

### 7.1 错误处理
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

### 7.2 命名约定
| 类型 | 格式 | 示例 |
|------|------|------|
| 模块/文件 | snake_case | `session_list_panel.rs` |
| 结构体/枚举 | CamelCase | `TrafficPanel`, `TrafficPanelEvent` |
| 函数/方法 | snake_case | `set_host_search()` |
| 常量 | SCREAMING_SNAKE_CASE | `MAX_RECORDS` |

### 7.3 Import 顺序
```rust
use std::...;           // 标准库
use external_crate::...; // 外部 crate
use crate::...;          // 当前 crate
use super::...;          // 父模块
```

## 8. 反模式（严禁出现）

| 反模式 | 说明 |
|--------|------|
| UI 层调用 tokio::spawn | 应通过 Service 层管理异步任务 |
| 在 Entity update 闭包中再次 update 同一 Entity | 会导致 panic |
| 使用已废弃 GPUI 类型 | `Model<T>`/`View<T>`/`AppContext`/`ModelContext<T>`/`WindowContext` — 当前使用 `Entity<T>`/`Context<T>`/`App`/`Window` |
| 不调用 cx.notify() 就期望 UI 更新 | 状态变更后必须调用 `cx.notify()` |
| 硬编码颜色 | 使用 `cx.theme().foreground`/`.muted_foreground`/`.border`/`.accent` |
| 新文件使用 mod.rs | 直接用模块名.rs（如 `proxy.rs` 而非 `proxy/mod.rs`） |
| 不调用 Skill 就写 GPUI 代码 | 必须先 `Skill("gpui")` + `Skill("gpui-component")` |

## 9. 当前已完成 Spec

| Spec | 状态 | 说明 |
|------|------|------|
| `ui-redesign-align` | ✅ 完成 | UI 布局对齐 design-review.html |
| `session-panel-align` | ✅ 完成 | 会话面板 Tree/List 视图 + 样式对齐 |
| `qianlier-full-implementation` | 📋 待执行 | 4 阶段 15 任务完整实施方案 |

## 10. 外部参考

| 文档 | 内容 |
|------|------|
| `design-review.html` | 视觉设计原型（UI 真值源） |
| `docs/qianlier-technical-design.md` | 技术设计文档 |
| `.trae/skills/gpui/SKILL.md` | GPUI 框架 skill 入口 |
| `.trae/skills/gpui-component/SKILL.md` | gpui-component 库 skill 入口 |
| `.trae/specs/qianlier-full-implementation/spec.md` | 完整技术实施方案 |
| `.trae/specs/qianlier-full-implementation/tasks.md` | 15 任务执行计划 |
| `.trae/specs/qianlier-full-implementation/checklist.md` | 验证检查清单 |
