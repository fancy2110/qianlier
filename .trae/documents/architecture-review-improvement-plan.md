# Qianlier 架构评审与改进规划

## 评审时间
2026-06-14

## 摘要

Qianlier 已完成从纯 GPUI 桌面应用到 **Tauri 2 + Svelte 5 + Zustand + Tailwind CSS 4** 的架构迁移。迁移本身是成功的，但**文档体系、AI 技能配置、编码规范、工程化配套全部停留在旧 GPUI 架构**，导致 AI 编码助手生成错误代码、开发者缺少准确参考。本文档从 **架构最佳实践、AI Skill 配置、文档管理** 三个维度进行全面评审，并给出可执行的改进规划。

---

## 一、架构评审

### 1.1 当前架构总览

```
┌─ 前端 Webview ──────────────────────────────────────────┐
│  Svelte 5 (25 组件) + Tailwind CSS 4 (@theme 令牌)       │
│  Zustand v5 vanilla (4 stores)                           │
│  @tauri-apps/api (invoke/listen)                        │
└───────────────────────┬─────────────────────────────────┘
                        │ Tauri IPC (17 commands)
┌─ Tauri 2 Rust Backend ───────────────────────────────────┐
│  commands/ (proxy, traffic, settings, pcap, vpn)         │
│  AppState { TrafficStore, Service, DaoSettings, tx }     │
│  Service → NetAgent trait → ProxyService/PcapService     │
│  setup.rs → broadcast event relay → 前端 listen         │
└───────────────────────┬─────────────────────────────────┘
                        │
┌─ Internal Crates ────────────────────────────────────────┐
│  crates/proxy/ (38 files, 完整 MITM 代理引擎)            │
│  crates/settings/ (配置持久化), crates/rpxy-lib/ (反向代理) │
│  其他 27 个通用工具库 (fs, net, text, git, util...)      │
└──────────────────────────────────────────────────────────┘
```

**评价**：架构分层清晰，SRP 良好。`NetAgent` trait 抽象使 Proxy/Pcap/Vpn 三模式切换干净。

### 1.2 架构优势

| # | 优势 | 说明 |
|---|------|------|
| 1 | **NetAgent trait 多态** | `Service.connect()` 根据模式工厂创建 agent，代码复用度高 |
| 2 | **bidirectional broadcast event relay** | `Service → broadcast → setup.rs → Tauri emit → frontend listen` 链路完整性好 |
| 3 | **Tauri State 依赖注入** | `State<'_, AppState>` 通过 Mutex 安全共享 Service/Settings/TrafficStore |
| 4 | **Frontend store 封装层** | `invoke/listen` 全部封装在 zustand store 内，Svelte 组件不直接调 IPC |
| 5 | **crates/proxy 独立引擎** | 38 文件的完整代理引擎，含 TLS MITM、WebSocket、HTTP/3、rewrite/storage/persistence |
| 6 | **Svelte 5 Runes 纯正** | 全项目统一使用 `$state/$derived/$effect/$props`，无 Svelte 4 旧 API 混用 |

### 1.3 架构缺陷（按严重程度排序）

#### P0：死代码与类型安全

| 文件 | 问题 | 影响 |
|------|------|------|
| [commands/types.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/commands/types.rs) | **407 行完全无用的重复定义**（DaoSettings/Service/TrafficRecord/TrafficStore 等），未被任何模块 import | 混淆 AI/开发者，编译无影响但维护负担大 |
| [service/traffic.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/service/traffic.rs) | 仅 3 行 re-export，与 [model/traffic.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/model/traffic.rs) 功能重叠 | 调用的间接层无价值 |
| [src/lib/styles/design-tokens.css](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/styles/design-tokens.css) | **未被任何文件引用**，且 `--color-bg` 值与 [app.css](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/app.css) 冲突 (`#17191d` vs `#0d0f13`) | 死文件 + 颜色冲突 |
| trafficStore 内部 `any` 类型 | `mapRecords(raws: any[])`, `isGraphQLRequest(raw: any)` 等 4 处 | 丧失类型安全 |

#### P1：内存泄漏与订阅清理

**25 个组件中仅 [StatusBar.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/StatusBar.svelte) 正确在 `onDestroy` 中取消订阅**。其余 14 个订阅组件未保存/未清理 unsubscribe 函数。zustand vanilla `subscribe()` 返回的取消函数若不调用，回调永久存留。

| 等级 | 组件数 | 代表组件 |
|------|--------|---------|
| ✅ 正确 | 1 | StatusBar |
| ⚠️ 已保存未清理 | 1 | SessionList（存了 `unsub` 但无 `onDestroy`） |
| ❌ 完全未处理 | 13 | RecordHeader, ContentTabs, OverviewTab, RequestTab, ResponseTab, HeadersTab, DiffPanel, ViewToggle, PcapPanel, VpnPanel, App, Toolbar |

#### P1：错误处理不一致

- **17 处 `let _ = sender.send(...)`** 静默丢弃 broadcast send 失败，分布在 [setup.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/setup.rs)、[service/mod.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/service/mod.rs)、[commands/proxy.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/commands/proxy.rs) 等文件
- [model/traffic.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/model/traffic.rs) 中不必要的 `unsafe impl Send/Sync for TrafficStore`（所有字段均为 `Send + Sync`）

#### P1：前端竞态条件

`$effect` 中发起 `invoke('get_traffic_detail', { id })` 的 9 个 tab 组件（RequestTab, ResponseTab, HeadersTab, CookiesTab, SslTab, TimingTab, NotesTab, GraphQLTab, DiffPanel）缺少 AbortController 或版本号检查，快速切换选中记录时旧请求结果可能覆盖新请求。

#### P2：缺失 `.gitignore` 条目

现有 `.gitignore` 缺少 `node_modules/`、`dist/`、`.svelte-kit/` 前端关键目录。

#### P2：测试覆盖率为零

- **前端**：0 个测试文件（无 vitest、无 @testing-library/svelte）
- **Rust backend**：0 个集成测试，仅 `settings.rs` (2) 和 `model/traffic.rs` (5) 共 7 个单元测试
- `crates/proxy` 有 30+ 个 `#[cfg(test)]` 模块，这是项目中唯一有测试覆盖的部分

---

## 二、AI Skill 配置评审

### 2.1 现状

| Skill 类型 | 文件位置 | 内容 | 有效性 |
|-----------|---------|------|--------|
| 项目规则 | `.trae/project_rules.md` | GPUI 架构 + Rust 编码规则 | **过时** — 描述的是 `app/qianlier/` 旧架构 |
| Agent 规则 | `AGENTS.md` | Rust/GPUI 编码规则 (143 行) | **过时** — 所有 API 参考均针对 GPUI |
| Agent 规则副本 | `CLAUDE.md` | **与 AGENTS.md 100% 相同** | **过时 + 冗余** |
| Rust Skill | `.trae/skills/rust.md` | tokio/anyhow/error 处理 | **部分可用** — 异步模式可复用 |
| GPUI Skill | `.trae/skills/gpui.md` | GPUI 组件构建 | **过时** — 不再使用 GPUI |
| GPUI Structured Skill | `.trae/skills/gpui/SKILL.md` + 21 个 reference 文件 | GPUI 框架全量参考 | **过时** — 不再使用 GPUI |
| gpui-component Skill | `.trae/skills/gpui-component/SKILL.md` + 2 个 reference | gpui-component 库 | **过时** — 不再使用 |
| Network Skill | `.trae/skills/network.md` | 代理/TLS/HTTP 架构 | **可复用** — 网络概念不变 |
| Async Skill | `.trae/skills/async.md` | tokio 异步模式 | **可复用** — tokio 仍在使用 |

**结论**：6 个 Skill 中仅 2 个（network, async）对当前架构有效。4 个完全过时。

### 2.2 缺失的关键 Skill

| 缺失 Skill | 重要性 | 原因 |
|-----------|--------|------|
| **Tauri 2** | 极高 | 命令注册、State 管理、IPC 模式、窗口 API、事件系统 |
| **Svelte 5** | 极高 | `$state/$derived/$effect/$props` runes、组件模式、store 集成、生命周期 |
| **Zustand** | 高 | vanilla API (`createStore`)、subscribe 模式、Svelte 集成最佳实践 |
| **Tailwind CSS 4** | 中 | `@theme` 令牌、CSS-first 配置、与 Tauri webview 兼容性 |

### 2.3 IDE 规则配置缺失

| IDE/工具 | 状态 | 建议 |
|----------|------|------|
| Cursor | `.cursor/rules/` 不存在 | 创建 Tauri 2 + Svelte 5 规则 |
| GitHub Copilot | `.github/copilot-instructions.md` 不存在 | 添加工作区级编码指令 |
| VS Code | `.vscode/settings.json` 存在但仅有基础配置 | 添加推荐扩展、formatOnSave |

---

## 三、文档管理评审

### 3.1 文档总量

| 类别 | 数量 | 状态 |
|------|------|------|
| 架构/编码文档 | 4 个（AGENTS.md, CLAUDE.md, project_rules.md, README.md） | 全部过时或冗余 |
| 技术方案文档 (`.trae/documents/`) | 19 个 | 大部分已完成/过时 |
| Spec 文档 (`.trae/specs/`) | 3 组 (每个 spec/tasks/checklist) | 已完成 |
| 变更日志 (`.trae/CHANGELOG.md`) | 1 个 | 过时（描述旧 GPUI 版本） |
| 路线图 (`.trae/ROADMAP.md`) | 1 个 | 与 verification_report.md 矛盾 |
| 其他计划 (.hermes/, .codex/) | 3 个 | 工具自动生成，无维护价值 |
| 产品文档 (`docs/`) | 4 个 | 部分可复用 |
| Skill 文件 (`.trae/skills/`) | 27 个 | 多数过时 |
| **总计** | **~74 个 .md 文件** | **约 60% 过时或冗余** |

### 3.2 严重冗余

| 冗余 | 详情 | 处理 |
|------|------|------|
| `AGENTS.md` = `CLAUDE.md` | 两文件逐字相同 (~6KB 各) | 删除 `CLAUDE.md` |
| `project_rules.md` 与 `AGENTS.md` 重叠 | 两者都包含 Rust/GPUI 编码规则 | 合并：AGENTS.md 保留核心规则，project_rules.md 聚焦架构描述 |
| `gpui.md` 与 `gpui/SKILL.md` 重叠 | 都描述 GPUI 用法 | 保留结构化 SKILL.md，删除 gpui.md |
| 19 个 `.trae/documents/*.md` | 多为已完成任务的方案文档 | 归档到 `archive/` |

### 3.3 文档过时

| 文件 | 过时程度 | 说明 |
|------|---------|------|
| `README.md` | 严重 | TODO 停留在 2026-01-27，不反映 Tauri 2 架构 |
| `AGENTS.md` | 严重 | 所有 API 参考均为 GPUI (v0.2.2) |
| `.trae/project_rules.md` | 严重 | 描述 `app/qianlier/src/` 旧目录结构 |
| `.trae/ROADMAP.md` | 中等 | 标记 160 项为 ✅，但验证审计仅确认 ~37 项完成 |
| `.trae/skills/*.md` | 严重 | 均面向旧 GPUI 技术栈 |
| `.trae/CHANGELOG.md` | 中等 | 最新条目为 GPUI 版本变更 |

---

## 四、改进规划（按优先级分 3 个 Phase）

### Phase 1：删除死代码与修复关键缺陷（立即可执行）

| # | 任务 | 涉及文件 | 预计影响 |
|---|------|---------|---------|
| **1.1** | 删除死代码文件 | 删除 `commands/types.rs` (407 行)、`service/traffic.rs` (3 行 re-export)、`src/lib/styles/design-tokens.css` | 减少 410+ 行死代码，消除颜色冲突 |
| **1.2** | 添加 `.gitignore` 缺失条目 | `.gitignore` 追加 `node_modules/`, `dist/`, `.svelte-kit/` | 防止构建产物误提交 |
| **1.3** | 删除 `unsafe impl Send/Sync` | [model/traffic.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/model/traffic.rs) 第 357-358 行 | 消除不安全代码标记 |
| **1.4** | 删除重复的 `CLAUDE.md` | 删除根目录 `CLAUDE.md` | 消除 100% 重复文件 |

### Phase 2：AI Skill 体系全面更新（核心改进）

| # | 任务 | 内容要点 | 优先级 |
|---|------|---------|--------|
| **2.1** | 更新 `AGENTS.md` | 替换所有 GPUI API 参考为 **Tauri 2**（`#[tauri::command]`, `State<AppState>`, `window.set_title()`, `emit/listen`）+ **Svelte 5**（`$state/$derived/$effect/$props`）+ **Zustand vanilla**（`createStore`, `subscribe`, `getState`）+ **Tailwind CSS 4**（`@theme`, `@import "tailwindcss"`） | 极高 |
| **2.2** | 更新 `.trae/project_rules.md` | 更新架构描述为当前 `src-tauri/ + src/` 结构、模块图、数据流向（Tauri IPC + Zustand subscribe 模式）、订阅清理规则（`onDestroy` 中必须 `unsubscribe()`） | 极高 |
| **2.3** | 创建 Tauri 2 Skill | `.trae/skills/tauri.md`：命令注册模式、State 管理、窗口 API、事件系统、IPC 类型安全（Rust `#[derive(Serialize)]` ↔ TypeScript interface） | 极高 |
| **2.4** | 创建 Svelte 5 Skill | `.trae/skills/svelte5.md`：runes 速查、组件模式、store 集成最佳实践（`$state` + `subscribe`）、`$effect` 竞态防御（AbortController/版本号） | 极高 |
| **2.5** | 创建 Zustand Skill | `.trae/skills/zustand.md`：vanilla API (`createStore`/`subscribe`/`getState`)、Svelte 集成模式、订阅清理模式 | 高 |
| **2.6** | 清理过时 Skill | 删除 `gpui.md`（与 `gpui/SKILL.md` 重叠）、保留 `network.md` 和 `async.md`（仍可用） | 中 |
| **2.7** | 添加 Cursor/VSCode 规则 | `.cursor/rules/` 中创建 `tauri-svelte.mdc`、`.vscode/settings.json` 添加推荐扩展（Svelte, Tauri, Rust Analyzer） | 中 |

### Phase 3：文档重构与管理规划（长期维护）

| # | 任务 | 内容要点 | 优先级 |
|---|------|---------|--------|
| **3.1** | 更新 `README.md` | 反映当前 Tauri 2 + Svelte 5 技术栈、构建命令（`pnpm dev`/`cargo tauri dev`）、项目结构树 | 极高 |
| **3.2** | 创建 `ARCHITECTURE.md` | 统一架构图（含 Tauri IPC 流、Zustand store 流、组件树）、技术选型说明、文件命名规范 | 高 |
| **3.3** | 创建 `CONTRIBUTING.md` | 新贡献者入门：环境搭建、开发流程、代码规范（引用 AGENTS.md）、提交规范 | 中 |
| **3.4** | 归档历史文档 | `.trae/documents/` 中已完成的 15+ 方案文档移至 `.trae/archive/`，仅保留当前活跃的 3-4 个 | 中 |
| **3.5** | 以 `verification_report.md` 为准更新 `ROADMAP.md` | 移除虚假完成标记，重新评估剩余工作量 | 中 |
| **3.6** | 更新 `CHANGELOG.md` | 新增 Tauri 2 迁移条目、Svelte 5 前端条目 | 低 |
| **3.7** | 同步删除过时的 `.hermes/` 和 `.codex/` 计划 | 工具自动生成，已完成/过时 | 低 |

---

## 五、执行顺序与预估工作量

| Phase | 任务数 | 预估时间 | 阻塞关系 |
|-------|--------|---------|---------|
| Phase 1 | 4 | 0.5h | 无阻塞，可立即执行 |
| Phase 2 | 7 | 2h | 2.1-2.2 (AGENTS.md/project_rules.md) 是核心，优先完成 |
| Phase 3 | 7 | 1.5h | 依赖 Phase 2 的内容作为参考 |

**建议执行顺序**：Phase 1 → Phase 2 (2.1-2.5) → Phase 3 (3.1-3.3) → Phase 2 (2.6-2.7) → Phase 3 (3.4-3.7)

---

## 六、验证标准

每个 Phase 完成后检查：

1. **Phase 1**：`cargo check --lib -p qianlier` 0 错误、`pnpm build` 0 错误、`git status` 显示预期删除/修改文件
2. **Phase 2**：AI 助手能正确回答关于 Tauri 命令注册、Svelte 5 `$state` 用法、Zustand subscribe 清理模式的问题
3. **Phase 3**：文件树中无过时文档被新开发者引用、README.md 包含准确的构建启动指令
