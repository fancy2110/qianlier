# Checklist

- [x] 会话项为双行布局：左列方法徽章 + 中列 host/path 堆叠 + 右列 status/duration/TLS 堆叠
- [x] 方法徽章有对应颜色的半透明背景（GET/蓝, POST/绿, PUT/黄, DELETE/红）
- [x] 方法徽章 `min-width: 38px`，`text-align: center`，`font-weight: 700`
- [x] TLS 指示器为 🔒 图标（绿色，`font-size: 9px`），而非 "TLS" 文本
- [x] 会话项无独立的 Size 列
- [x] 无列排序头部栏（无 `render_column_headers`）
- [x] 选中项左侧有 2px accent 色边框 + 半透明蓝色背景
- [x] ViewToggle 按钮标签为 "Tree" / "List"（非 "Structure" / "Sequence"）
- [x] ViewToggle 样式为紧凑 segmented 风格
- [x] 过滤芯片为 `rounded(cx.theme().radius)` 矩形（非 pill）
- [x] 活跃过滤芯片 accent 背景 + 白色文字
- [x] 侧边栏不渲染 ModePanel（`mode_panel` 字段和渲染调用已删除）
- [x] `device_list.rs` / `ModePanel` 无外部破坏性引用
- [x] `cargo build` 零错误
- [x] 默认排序保留：按 Duration 降序
- [x] `sort_records` 函数保留（供 `build_items_from_records` 使用）
