# 迭代变更记录

> **格式**：日期倒序，按版本分组，标注类型（feat/fix/refactor/docs/chore/test）
> **更新规则**：每次功能迭代完成后，在此文件顶部追加记录。

---

## v0.1.0 (开发中)

### 2026-04-24 — Phase 0.1 代码清理 + Phase 0.2 错误处理加固

- **refactor**: 清理 `main.rs` — 移除注释死代码块、未使用的 watch channel、`println!` 替换为 `eprintln!`
- **fix**: 替换 `main.rs` 硬编码占位数据 — `session_id`/`0.0.0`/`zed` 改为语义化值（APP_NAME/CARGO_PKG_VERSION）
- **chore**: 删除空文件 `app/qianlier/src/state.rs`
- **fix**: 替换 `status_bar.rs` 硬编码 `https://www.baidu.com` 为语义化状态文本 "Ready"
- **fix**: 清理多个文件中未使用的 `use` imports（`AppContext`、`Edges`、`std::path::Display`、`SettingsStore`、`ResultExt`）
- **fix**: `service/core.rs` — `rx.recv().unwrap()` 替换为 `while let Ok(cmd) = rx.recv()`，`println!` 替换为 `debug!`
- **fix**: `service/proxy/mod.rs` — `.expect("Failed to build tokio runtime")` 替换为 `match` + `error!`，`tokio_runtime` 改为 `Option<Arc<Runtime>>` 优雅处理
- **fix**: `lib.rs` — `.expect("failed to open/update window")` 替换为 `match` + `error!` 日志；`let _ = window.update(...)` 替换为 `.ok()`
- **fix**: `boot_tasks.rs` — `.expect("failed to create http client")` 替换为 `match` + `error!`
- **fix**: `log.rs` — `.expect("Failed to create log directory/open log file")` 替换为 `match` + 回退到 stdio 日志；移除 `println!` 和注释代码块
- **fix**: `themes.rs` — `let _ = std::fs::write(...)` 替换为 `if let Err(err)` + `warn!` 日志
- **fix**: `dao_settings.rs` — `let _ = std::fs::create_dir_all(...)` 替换为 `if let Err(err)` + `warn!` 日志
- **fix**: `capture_context.rs` — `todo!()` panic 替换为 `anyhow::bail!` 错误返回

### 2026-04-24 — AI Code 工程化配置完善

- **chore**: 重写 `.trae/config.yaml`，新增 commands/rules/skills/changelog/roadmap 完整配置段
- **docs**: 新建 `.trae/project_rules.md` — AI 编码上下文文件（架构/数据流/编码约定/反模式）
- **docs**: 新建 `.trae/skills/` 目录及 4 个技能参考文件：
  - `rust.md` — Rust 编码模式、错误处理、GPUI 类型速查
  - `gpui.md` — GPUI 组件构建、Tree/TabBar/Settings 使用、主题样式
  - `network.md` — 代理架构、TLS 处理、pcap 抓包、安全实践
  - `async.md` — tokio Runtime 管理、mpsc 管道、CancellationToken、Task 生命周期
- **docs**: 新建 `.trae/CHANGELOG.md` — 迭代变更记录（本文件）
- **docs**: 新建 `.trae/ROADMAP.md` — 产品级交付路线图与任务分解

### 2026-01～2026-04 — 核心功能开发

- **feat**: 实现 `ProxyService` — 代理启动/停止/流量中转（`service/proxy/mod.rs`）
- **feat**: 实现 `DaoSettings` — 代理配置持久化 + observe 自动保存（`crates/settings/dao_settings.rs`）
- **feat**: 实现 `SessionPanel` — 流量会话列表 + TreeState 展示（`ui/session_list_panel.rs`）
- **feat**: 实现 `ContentPanel` — 详情面板 + Overview/Payload Tab 切换（`ui/content/`）
- **feat**: 实现 `StatusBar` — 底部状态栏（`ui/status_bar.rs`）
- **feat**: 实现 `SettingsWindow` — 设置窗口 + General/Proxy/Update/About 页面（`ui/settings/`）
- **feat**: 实现 `DevicePanel` — 网卡设备列表（`ui/device_list.rs`）
- **feat**: 完善 `Home` 主页面布局 — h_resizable 分栏 + 事件订阅（`home.rs`）
- **feat**: 完善 `AppTitleBar` — 连接/断开事件发射（`title_bar.rs`）
- **feat**: 实现 `crates/proxy` — HTTP/HTTPS 代理核心库（server/handler/forwarder/storage/record）
- **feat**: 实现 `crates/task_graph` — 启动任务 DAG 调度器 + `define_boot_task!` 宏
- **refactor**: 项目名称变更为 Qianlier（首字母大写）
- **feat**: 实现 `CoreService` — pcap 设备管理 + 独立线程（`service/core.rs`）
- **feat**: 引入 `rpxy-lib` — 参考代理库（HTTP3/QUIC/负载均衡/缓存）

### 2025-12-25 — 项目基础搭建

- **feat**: 完成全局菜单配置，打通菜单基础框架（`app_menus.rs`）
- **feat**: 基于 gpui v0.2.2 + gpui-component v0.5 初始化桌面应用骨架
- **feat**: 增加全局 app 配置文件（`config.rs`）
- **chore**: 建立 Rust workspace 结构（`crates/` + `app/` + `rpxy-lib/`）
- **docs**: 编写 Trae 初始配置计划
- **docs**: 编写工程规范文档（`engineering-specs.md`）
- **docs**: 编写 GPUI 框架规则文档（`gpui-framework-rules.md`）
- **docs**: 编写 Rust 最佳实践文档（`rust-best-practices.md`）

---

## 变更类型说明

| 标记 | 含义 |
|------|------|
| `feat` | 新功能 |
| `fix` | 缺陷修复 |
| `refactor` | 代码重构（不改变功能） |
| `docs` | 文档变更 |
| `chore` | 构建/配置/工具链变更 |
| `test` | 测试变更 |
| `perf` | 性能优化 |
