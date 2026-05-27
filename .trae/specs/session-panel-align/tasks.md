# Tasks

- [x] Task 1: 重构 List View 会话项布局 — 从单行 7 列表格改为双行紧凑布局
  - [x] 左列：方法彩色徽章（38px 宽，`min-width: 38px`，半透明背景 + 方法对应色，居中对齐）
  - [x] 中列：`v_flex` 堆叠 host（`font-weight: 500`, `truncate`）+ path（`text_xs`, muted 色, monospace, `truncate`）
  - [x] 右列：`v_flex` 堆叠 status-row + duration，`align-items: flex-end`
  - [x] status-row 内：状态码（`font-weight: 600`, 彩色）+ 🔒 图标（仅 TLS，绿色，`text_xs`）
  - [x] 移除独立的 Size 列渲染代码
  - [x] 移除列排序头部栏 `render_column_headers`
  - [x] 保留 `sort_records` 函数用于默认排序

- [x] Task 2: ViewToggle 重命名 + 样式对齐
  - [x] `ViewMode::Structure` → `ViewMode::Tree`，`ViewMode::Sequence` → `ViewMode::List`
  - [x] 按钮标签 "Structure"→"Tree"、"Sequence"→"List"
  - [x] 对齐设计稿 `.view-toggle` 紧凑 segmented 风格

- [x] Task 3: 选中项高亮 — 左侧蓝色边框 + 半透明背景
  - [x] 选中项添加 `border_left_2()` + `border_color(accent)` + 背景 `rgba(59,130,246,0.12)`
  - [x] 通过 `selected_record` 判断当前选中项并应用样式

- [x] Task 4: 过滤芯片样式调整 — `rounded_full()` → `rounded(theme.radius)` 矩形
  - [x] 将所有过滤芯片的 `rounded_full()` 替换为 `rounded(cx.theme().radius)`
  - [x] 活跃芯片保持 accent 背景 + 白色文字

- [x] Task 5: 移除侧边栏 ModePanel
  - [x] 删除 `mode_panel` 字段（`Entity<ModePanel>`）
  - [x] 删除构造函数中的 `cx.new(|cx| ModePanel::new(window, cx))`
  - [x] 删除 `render()` 中的 `.child(self.mode_panel.clone())`
  - [x] 删除 `use crate::ui::device_list::ModePanel` import
  - [x] 核查 `device_list.rs` 是否被其他位置引用，确保无破坏

- [x] Task 6: 编译验证
  - [x] `cargo build` 零错误
  - [x] 确认 `ModePanel` 移除后无编译错误

# Task Dependencies
- Task 1 可与 Task 2、3、4 并行
- Task 5 独立
- Task 6 依赖所有前置任务
