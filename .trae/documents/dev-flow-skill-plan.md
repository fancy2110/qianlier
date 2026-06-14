# Qianlier 开发流程优化 Skill 创建计划

## 目标

创建一个 Trae AI Skill (`qianlier-dev-flow`)，自动化完整的开发迭代闭环：
1. 审查当前工程状态 → 制定改进计划
2. 根据计划推进迭代（分步实施）
3. 验证改进效果（编译 + 构建）
4. 根据产出更新工程技术上下文（架构文档、AGENTS.md、Skills、README.md 等）

## 现状分析

### 现有 Skill 体系

| Skill | 类型 | 格式 |
|-------|------|------|
| `tauri.md` | 平台参考 | 平铺 `.md`（无 frontmatter） |
| `svelte5.md` | 前端参考 | 平铺 `.md`（无 frontmatter） |
| `zustand.md` | 状态管理参考 | 平铺 `.md`（无 frontmatter） |
| `network.md` | 网络架构参考 | 平铺 `.md`（无 frontmatter） |
| `async.md` | 异步编程参考 | 平铺 `.md`（无 frontmatter） |
| `rust.md` | Rust 编码参考 | 平铺 `.md`（无 frontmatter） |
| `gpui/SKILL.md` | GPUI 框架（legacy） | **结构化**（frontmatter + 子目录 + references/） |
| `gpui-component/SKILL.md` | GPUI 组件库（legacy） | **结构化**（frontmatter + 子目录 + references/） |

**问题**：当前所有活跃 Skill 都是"知识参考型"（被动查阅），缺少一个"流程驱动型" Skill 来自动化开发闭环。

### 需要更新的文档清单（迭代产出物）

根据 AGENTS.md 第 4 条规定，迭代完成后必须保持以下文档同步：

| 文档 | 路径 | 更新触发条件 |
|------|------|-------------|
| 编码规则 | `AGENTS.md` | 编码规范变化、新反模式发现 |
| 项目规则 | `.trae/project_rules.md` | 架构变更、模块增删、数据流变化 |
| 技术 Skills | `.trae/skills/tauri.md`, `svelte5.md`, `zustand.md` | API 使用模式变化、新最佳实践 |
| 项目 README | `README.md` | 技术栈变更、构建命令变化、新功能 |
| 架构文档 | `ARCHITECTURE.md` | 架构变更、组件增删（未来创建） |

## 方案设计

### Skill 名称

`qianlier-dev-flow`

### Skill 位置

`.trae/skills/qianlier-dev-flow/SKILL.md`

### Skill 格式

遵循 skill-creator 规范的结构化格式：
- frontmatter 包含 `name` + `description`
- body 包含完整工作流指南

### 核心工作流（4 步闭环）

```
┌──────────────────────────────────────────────────┐
│ Step 1: REVIEW & PLAN                            │
│  - 审查当前工程状态（文件树、依赖、测试覆盖）      │
│  - 识别问题（编译警告、代码坏味、文档过时）        │
│  - 输出 .trae/documents/dev-flow-*.md 计划文件     │
└──────────────┬───────────────────────────────────┘
               │ 用户审批
               ▼
┌──────────────────────────────────────────────────┐
│ Step 2: ITERATE                                  │
│  - 按计划分步实施修改                             │
│  - 使用 TodoWrite 跟踪进度                       │
│  - 每步完成后标记 completed                      │
└──────────────┬───────────────────────────────────┘
               │
               ▼
┌──────────────────────────────────────────────────┐
│ Step 3: VERIFY                                   │
│  - cargo check --lib -p qianlier (Rust 0 errors) │
│  - pnpm build (前端 0 errors)                     │
│  - 编译失败 → 回到 Step 2 修复                   │
└──────────────┬───────────────────────────────────┘
               │ 通过
               ▼
┌──────────────────────────────────────────────────┐
│ Step 4: UPDATE CONTEXT                           │
│  - 更新 AGENTS.md (如编码规则变化)               │
│  - 更新 .trae/project_rules.md (如架构变化)       │
│  - 更新 Skills (如 API 模式变化)                 │
│  - 更新 README.md (如功能/命令变化)               │
│  - 归档过时文档 (如方案文档)                      │
│  - 更新 CHANGELOG.md / ROADMAP.md                │
└──────────────────────────────────────────────────┘
```

### 关键决策

**Q1: Skill 是平铺 .md 还是结构化子目录？**

采用**结构化子目录**（`.trae/skills/qianlier-dev-flow/SKILL.md`），原因：
- 与 skill-creator 规范一致
- 支持 frontmatter 元数据（name/description）
- 未来可扩展 references/ 子目录存放工作流检查清单

**Q2: 调用时机是什么？**

以下任一条件触发：
- 用户明确要求执行开发迭代（"检查工程/修复问题/优化代码/跑一遍验证"）
- 编译出现新 error/warning 需要修复
- 用户要求创建 Plan → 执行 → 验证 → 归档的完整流程
- 连续多轮对话后用户指示"收尾/归档"

**Q3: 是否自动触发？**

不自动触发。需要用户显式指令（如 "run dev-flow"），避免非预期行为。

## 涉及文件

| 操作 | 文件路径 |
|------|---------|
| **创建** | `.trae/skills/qianlier-dev-flow/SKILL.md` |

## 验证方法

1. 文件存在：`.trae/skills/qianlier-dev-flow/SKILL.md`
2. frontmatter 格式正确（name + description 字段）
3. 内容覆盖 4 个步骤的完整操作指南
4. 步骤中包含具体命令（cargo check / pnpm build）和文件路径引用
