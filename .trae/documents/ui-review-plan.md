# UI Review & Fix Plan

## Summary

全面审查前端 UI 代码，修复样式不正确、书签样式不佳、布局溢出三类问题。涉及 1 个全局 CSS 文件 + 5 个 Svelte 组件。

---

## Current State Analysis

### 项目结构回顾

| 层 | 文件 | 用途 |
|---|------|------|
| 全局样式 | `src/app.css` (1988行) | Tailwind CSS 4 `@theme` + CSS 自定义属性 + 全局 class |
| 根布局 | `src/App.svelte` | `flex-col h-screen` → TitleBar / Toolbar / main / StatusBar |
| 主工作区 | `src/lib/components/proxy/ProxyPanel.svelte` | CSS Grid 三列：sidebar / resize-handle / detail |
| 标签页容器 | `src/lib/components/proxy/ContentTabs.svelte` | 根据 record 类型渲染 HTTP tabs / WebSocket / GraphQL / DiffPanel |
| 书签标签页 | `src/lib/components/proxy/tabs/RequestTab.svelte` | 书签导航：Request Line / Headers / Body |
| 书签标签页 | `src/lib/components/proxy/tabs/ResponseTab.svelte` | 书签导航：Status / Headers / Body |

### 关键 CSS 布局链路

```
App (h-screen, flex-col)
└─ main (flex-1, overflow-hidden)
   └─ .workspace (h:100%, grid: auto 8px 1fr, overflow:hidden)
      └─ .detail (grid: auto auto 1fr)
         ├─ RecordHeader (auto, ~40px)
         ├─ .tabs (auto, ~32px)
         └─ .tab-content (1fr, overflow:auto, flex-col)  ← 滚动容器
            └─ .bm-layout (flex:1, flex-row)
               ├─ .bm-nav (128px, border-right)
               └─ .bm-content (flex:1, overflow-y:auto)  ← 内部滚动

DiffPanel 路径:
   .detail (grid: auto auto 1fr)
   └─ .diff-panel (h:100%)  ← 只占 auto 行，1fr 行空置
```

---

## Proposed Changes

### Change 1: 修复 `.sidebar` 的 `min-width` 冲突

- **文件**: `src/app.css` — `.sidebar` 规则 (L319-325)
- **问题**: `min-width: 240px` 被紧随其后的 `min-width: 0` 覆盖，失效
- **修复**: 删除多余的 `min-width: 0`（保留 `min-width: 240px` 由 JS 动态约束）
- **原因**: `ProxyPanel.svelte` 中 JS 已通过 `Math.max(SIDEBAR_MIN, ...)` 确保不跌破 240px，CSS 的 `min-width: 240px` 是冗余但正确的后备保护，`min-width: 0` 破坏了该保护

### Change 2: 修复 DiffPanel 高度不充满问题

- **文件**: `src/lib/components/proxy/ContentTabs.svelte` (L36-37)
- **问题**: DiffPanel 作为 `.detail` grid 的第二个子元素（行 2: auto），无法填满整行；行 3 (1fr) 空置
- **修复**: 当 `diffIds` 存在时，将 DiffPanel 包裹在一个 `flex-1 overflow-hidden` 的容器中，不再使用 `.tabs` + `.tab-content` 的双元素结构，改用单一容器：
  ```svelte
  {#if diffIds}
    <div class="diff-wrapper">
      <DiffPanel />
    </div>
  ```
  同时修改 `.detail` grid 为 `grid-template-rows: auto minmax(0, 1fr)`（2行），其中第一行是 RecordHeader，第二行是所有内容：

- **文件**: `src/app.css` — `.detail` 规则 (L699-705)
  - 将 `grid-template-rows: auto auto minmax(0, 1fr)` 改为 `grid-template-rows: auto minmax(0, 1fr)`
  - ContentTabs 内正常模式时，`.tabs` + `.tab-content` 放在一个容器中：
    ```svelte
    <div class="flex flex-col min-h-0">
      <div class="tabs">...</div>
      <div class="tab-content">...</div>
    </div>
    ```

### Change 3: 消除 `.tab-content` 与 `.bm-layout` 双重滚动条

- **文件**: `src/app.css` — `.tab-content` 规则 (L804-810)
- **问题**: `.tab-content` 有 `overflow: auto`，内部的 `.bm-content` 也有 `overflow-y: auto`，导致可能同时出现两个滚动条
- **修复**: 
  1. 将 `.tab-content` 的 `overflow: auto` 改为 `overflow: hidden`（保持 `min-height: 0`，作为 flex column 容器）
  2. `.bm-layout` 内部的 `.bm-content` 已有 `overflow-y: auto`，可正确处理书签内容的滚动
  3. 为无书签的标签页增加滚动支持：
     - **`src/lib/components/proxy/tabs/OverviewTab.svelte`**: 在 `.detail-stack` 上添加 `overflow-y: auto`
     - **`src/lib/components/proxy/tabs/TimingTab.svelte`**: 在 `.timing-tab` 上添加 `overflow-y: auto`、`height: 100%`
     - **`src/lib/components/proxy/tabs/NotesTab.svelte`**: `.notes-tab` 已有 `height: 100%`，无需额外修改
- **文件**: `src/app.css` — `.detail-stack` (L812-819): 添加 `overflow-y: auto; min-height: 0;`
- **文件**: `src/lib/components/proxy/tabs/TimingTab.svelte` — `.timing-tab` 样式: 添加 `overflow-y: auto; min-height: 0;`

### Change 4: 优化书签导航样式（简洁化）

- **文件**: `src/app.css` — `.bm-nav`, `.bm-item`, `.bm-layout` 规则 (L825-878)
- **改进方向**:
  1. **缩小导航宽度**: `128px` → `100px`（"Request Line" 在 12px 字体下约 88px，100px 足够了）
  2. **激活态增强**: 当前仅 `border-left: 2px solid var(--blue)` 不够明显，改为：
     - 左侧边框加粗到 2.5px
     - 添加柔和的右侧渐变背景
     - 文字颜色改为 `var(--text)`（更高对比度）
  3. **导航项紧凑化**: `height: 32px` → `height: 28px`，`padding: 0 14px` → `padding: 0 10px`
  4. **添加 hover 过渡动画**: `transition: background 0.12s, color 0.12s, border-color 0.12s`
- **具体 CSS 修改**:

```css
.bm-nav {
  width: 100px;
  min-width: 100px;
  /* ...其余不变 */
}

.bm-item {
  height: 28px;          /* 32px → 28px */
  padding: 0 10px;       /* 14px → 10px */
  border-left: 2px solid transparent;
  font-size: 11px;       /* 12px → 11px */
  transition: background 0.12s, color 0.12s, border-color 0.12s;
  /* ...其余不变 */
}

.bm-item.active {
  color: var(--text);
  border-left: 2.5px solid var(--blue);
  background: linear-gradient(to right, rgba(79, 140, 255, 0.08), transparent);
  font-weight: 650;
}
```

### Change 5: 避免 `RecordHeader` 小屏幕溢出

- **文件**: `src/lib/components/proxy/RecordHeader.svelte`
- **问题**: `.request-summary` 中状态码 + TLS + 协议 + 大小 + 耗时在窄屏可能溢出
- **修复**: 为 `.request-summary` 添加 `overflow: hidden; flex-shrink: 1;` 并通过 `@container` 查询在 sidebar 窄于 280px 时隐藏次要信息（`.request-summary` 中除状态码外的内容）

---

## Assumptions & Decisions

1. **不创建新组件**: 所有修改限于现有 CSS 和已有组件内样式，不新增组件文件
2. **保持现有功能不变**: 书签切换逻辑、DiffPanel 交互、session 选择等行为不受影响
3. **不引入新的 CSS 变量体系**: 继续使用现有的 `:root` 自定义属性（`--text`, `--blue` 等），不迁移到 Tailwind v4 `@theme` 的 `--color-*` 体系
4. **DiffPanel 修复采用包裹容器方案**: 不改变 DiffPanel 内部实现，仅在 ContentTabs 中增加包裹层
5. **书签宽度 100px**: `min-width: 100px` 足够容纳最长的 "Request Line" (12px × 11chars ≈ 88px + padding)
6. **不修改 Tailwind 配置**: `@tailwindcss/vite` 插件配置保持不变

---

## Verification Steps

1. **启动开发服务器**: `pnpm dev` 或 `cargo tauri dev`
2. **检查 sidebar**: 拖拽 sidebar 到最小宽度，确认不跌破 240px
3. **检查 DiffPanel**: 选中两条记录进入 diff 模式，确认 DiffPanel 占满 detail 区域高度，无空白
4. **检查书签标签页**: 在 Request/Response 标签页中，确认：
   - 书签宽度减小到 100px
   - 激活态视觉突出（渐变背景 + 加粗边框）
   - 仅内容区域滚动，无双重滚动条
5. **检查 Overview/Timing/Notes 标签页**: 切换到这些标签页，确认内容可以正常滚动
6. **检查 RecordHeader 窄屏**: 缩小窗口宽度，确认状态栏项目不溢出、适当隐藏次要信息
7. **运行构建检查**: `pnpm build` 确认无编译错误
