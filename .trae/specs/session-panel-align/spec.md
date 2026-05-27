# SessionPanel Design Alignment Spec（修订版）

## Why
当前 `session_list_panel.rs` 与 `design-review.html` 存在以下偏差：会话项布局为单行多列表格而非设计稿的双行紧凑布局；TLS 指示器为 "TLS" 文本而非 🔒；侧边栏渲染了不应存在的 ModePanel 组件；Structure/Sequence 命名与设计稿的 Tree/List 不一致。需要逐项对齐。

## What Changes
- 重构 **List View** 会话项布局：从 7 列表格改为双行紧凑布局（方法徽章 | host+path 堆叠 | status+duration+TLS 纵向堆叠）
- 移除 List View 中的 Size 列和列排序头部栏
- TLS 指示器从 "TLS" 文本改为 🔒 图标
- ViewToggle 重命名：Structure→Tree、Sequence→List
- **删除侧边栏内嵌的 ModePanel 组件**
- 选中条目增加左侧蓝色边框高亮
- 过滤芯片样式调整：`rounded_full()` → `rounded(4px)`，活跃芯片 accent 背景 + 白色
- Tree View（原 Structure）暂保持现状，后续迭代对齐 Tree 模式设计

## Impact
- Affected specs: `ui-redesign-align`
- Affected code: `app/qianlier/src/ui/session_list_panel.rs`

## MODIFIED Requirements

### Requirement: List View 会话项布局
系统 SHALL 将会话列表项渲染为紧凑双行布局（对齐设计稿 `.session-item`）：

```
┌──────────────────────────────────────────────────┐
│ [GET] api.github.com                 200  🔒    │
│       /repos/zed-industries/zed      142ms       │
└──────────────────────────────────────────────────┘
```

- **左列** (`min-width: 38px`)：HTTP 方法彩色徽章（半透明背景 + 方法对应色），`font-weight: 700`，`text-align: center`
- **中列** (`flex: 1, min-width: 0`)：
  - 行1：host（`font-weight: 500`, `truncate`）
  - 行2：path（`font-size: 10px`, muted 色, `truncate`, `font-family: monospace`）
- **右列** (`min-width: 60px`, `flex-direction: column`, `align-items: flex-end`)：
  - 行1：状态码（`font-weight: 600`, 彩色）+ 🔒 图标（仅 TLS 连接，绿色, `font-size: 9px`）
  - 行2：耗时（muted 色, `font-size: 10px`, 格式 "234ms"）

#### Scenario: GET 请求展示
- **WHEN** 渲染一条 GET api.github.com → 200, 234ms 的记录
- **THEN** 左列显示蓝色 "GET" 徽章
- **AND** 中列上显示 "api.github.com"，下显示 "/repos/zed-industries/zed"
- **AND** 右列上显示绿色 "200" + 耗时 "234ms"

#### Scenario: HTTPS 连接展示 TLS 图标
- **WHEN** 渲染一条 TLS 启用的记录
- **THEN** 右列状态码行显示绿色 🔒 图标
- **WHEN** 渲染一条非 TLS 记录
- **THEN** 不显示 TLS 图标

#### Scenario: 无 Size 列和列头
- **WHEN** List View 渲染
- **THEN** 不显示 Size（响应大小）列
- **AND** 不显示列排序头部栏

### Requirement: ViewToggle 重命名
系统 SHALL 将视图切换按钮从 "Structure/Sequence" 重命名为 "Tree/List"，样式对齐设计稿 `.view-toggle`（紧凑 segmented 风格）。

### Requirement: 选中项视觉
系统 SHALL 为选中项添加左侧 2px accent 色边框（`border-left: 2px solid var(--accent)`）和半透明蓝色背景（`rgba(59,130,246,0.12)`）。

### Requirement: 过滤芯片样式
系统 SHALL 将过滤芯片样式从 `rounded_full()` pill 改为 `rounded(cx.theme().radius)` 矩形，活跃芯片 bg=accent, text_color=foreground。

## REMOVED Requirements

### Requirement: 移除侧边栏内嵌 ModePanel
**Reason**: 设计稿中模式选择器位于 Toolbar，侧边栏无此组件。
**Migration**: 删除 `mode_panel` 字段和 `render()` 中的渲染调用。核查 `device_list.rs`/`ModePanel` 的外部引用。

### Requirement: 移除 List View 列排序头部
**Reason**: 设计稿 List View 无独立的列排序头部栏。
**Migration**: 删除 `render_column_headers` 方法和 `SortColumn` 枚举。保留默认按 Duration 降序排列逻辑（`sort_records` 函数）。
