# Trae AI Code 配置使用指南

## 1. 目录结构

```
.trae/
├── config.yaml              # AI Code 主配置文件（项目/命令/规则/Skills/路线图）
├── project_rules.md         # AI 编码上下文（架构/数据流/编码约定/反模式）
├── engineering-specs.md     # 工程规范（含 AI Code 辅助规范）
├── gpui-framework-rules.md  # GPUI 框架开发规则
├── rust-best-practices.md   # Rust 最佳实践规范
├── skills/                  # 技能参考文件
│   ├── rust.md              # Rust 编码模式、错误处理、类型速查
│   ├── gpui.md              # GPUI 组件构建、事件/渲染/主题
│   ├── network.md           # 网络编程：代理/TLS/pcap/安全
│   └── async.md             # 异步编程：tokio/mpsc/CancellationToken
├── documents/               # 设计文档
│   ├── Trae 初始配置计划.md
│   └── proxy_implementation_plan.md
├── CHANGELOG.md             # 迭代变更记录
├── ROADMAP.md               # 产品交付路线图
└── README.md                # 本文件
```

## 2. 文件说明

### 2.1 核心配置

| 文件 | 作用 | 何时修改 |
|------|------|---------|
| `config.yaml` | AI Code 总控：定义项目信息、开发命令、编码规则、技能清单 | 新增依赖/框架/规则时 |
| `project_rules.md` | AI 编码上下文：架构概述、数据流、编码约定、反模式清单 | 架构变更/新增模块/发现新反模式时 |
| `.rules` | IDE 自动加载的编码指南（项目根目录） | 编码风格要求变更时 |

### 2.2 规范文档

| 文件 | 作用 | 何时修改 |
|------|------|---------|
| `engineering-specs.md` | 完整工程规范 + AI Code 辅助规范 + 配置文件索引 | 工程流程/工具/目录结构变更时 |
| `rust-best-practices.md` | Rust 语言级最佳实践 | Rust 新特性采用/编码规范调整时 |
| `gpui-framework-rules.md` | GPUI 框架使用规则 | GPUI API 版本升级/新模式沉淀时 |

### 2.3 技能参考

| 文件 | 面向场景 |
|------|---------|
| `skills/rust.md` | AI 需要写 Rust 业务逻辑 / 错误处理 / 依赖引入 |
| `skills/gpui.md` | AI 需要构建 UI 组件 / 事件处理 / 主题样式 |
| `skills/network.md` | AI 需要修改代理 / TLS / pcap 抓包代码 |
| `skills/async.md` | AI 需要管理 tokio Runtime / mpsc channel / 异步任务 |

### 2.4 项目管理

| 文件 | 作用 |
|------|------|
| `CHANGELOG.md` | 版本迭代变更记录，每次功能完成后更新 |
| `ROADMAP.md` | 产品交付路线图，包含 Phase 0-4 的任务分解与状态 |
| `documents/` | 设计文档和实现计划存档 |

## 3. 使用方式

### 3.1 AI 编码自动遵循

Trae IDE 中的 AI Agent 会自动读取上述配置文件作为编码上下文。修改 `.trae/` 下的文件后，AI 的行为会立即生效。

### 3.2 开发命令

修改代码后，在终端运行验证：

```bash
cargo check --workspace                     # 编译检查
cargo clippy --workspace -- -D warnings     # Lint 检查
cargo fmt --all -- --check                  # 格式检查
cargo test --workspace                      # 全量测试
```

### 3.3 迭代更新流程

1. 完成一项功能 → 更新 `CHANGELOG.md`
2. 完成一个 Phase → 更新 `ROADMAP.md` 中的复选框
3. 发现新反模式 → 追加到 `project_rules.md` 第 7 节
4. 新增依赖/框架 → 更新 `config.yaml` 中的 frameworks

## 4. 维护约定

- **config.yaml** 由项目维护者统一管理
- **skills/ 目录** 随项目技术栈演进同步更新
- **CHANGELOG.md** 每次 PR 合并时由开发者追加
- **ROADMAP.md** 每周迭代计划时更新状态
- **project_rules.md** 发现架构级问题或新增模块时更新
