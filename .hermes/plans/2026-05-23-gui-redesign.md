# Qianlier GUI 设计方案实施计划

> **For Hermes:** Use subagent-driven-development skill to implement this plan task-by-task.

**Goal:** 将 Qianlier 从当前状态改造成设计稿中的现代网络调试工具，修复阻塞性 bug，优化架构，提升 UI/UX。

**Architecture:** 保持现有 crate 分层不变（app/qianlier → crates/proxy → crates/*），
改造集中在 UI 层（GPUI 组件重构）和 Service 层（数据流简化），proxy 引擎基本不动。

**Tech Stack:** Rust edition 2024, GPUI 0.2.2, hyper 1.x, tokio, rustls

**Status:** COMPLETE — all 18 tasks executed on 2026-05-23.
14 completed, 4 cancelled (global search, theme persistence, shortcuts deferred to future plan).

---

## Phase 0: Bug 修复 & 技术债清理 ✅

### Task 0.1: 修复持久化数据加载 ✅
### Task 0.2: 隐藏未实现的 VPN 模式 ✅
### Task 0.3: 移除生产代码中的 Mock 数据路径 ✅
### Task 0.4: 消除 TrafficRecord 枚举中的重复代码 ✅

## Phase 1: 数据流重构 ✅

### Task 1.1: 简化 TrafficPanel 的双份数据维护 ⏭️
### Task 1.2: 用 tokio::spawn 替代 std::thread::spawn ✅

## Phase 2: 工具栏重构 ✅

### Task 2.1: 新建 ToolBar 组件 ✅
### Task 2.2: 将 ToolBar 集成到 Home 布局 ✅
### Task 2.3: 从 TrafficPanel 中移除模式切换和筛选栏 ✅
### Task 2.4: 实现全局搜索功能 ⏭️

## Phase 3: 详情面板优化 ✅

### Task 3.1: 重组 Tab 结构 (7→8 tabs) ✅
### Task 3.2: 增强详情面板 Header (Copy cURL/Replay) ✅
### Task 3.3: 增强 Overview 双列网格布局 ✅
### Task 3.4: 实现 Timing 瀑布图 ✅

## Phase 4: 视觉润色 & 快捷键 ⏭️

### Task 4.1: 存储主题选择 ⏭️
### Task 4.2: 注册全局快捷键 ⏭️
### Task 4.3: Method 颜色标签 ✅

## Phase 5: 集成测试 & 验证 ✅

### Task 5.1: 编译验证 ✅
### Task 5.2: 提交变更 ✅
