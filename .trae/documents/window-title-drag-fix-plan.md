# 窗口标题与拖拽修复计划

## 当前状态分析

### 窗口配置 (`tauri.conf.json`)
```json
{
  "title": "Qianlier — Traffic Inspector",  // 标题已配置
  "titleBarStyle": "Overlay",                 // macOS 叠加标题栏
  "hiddenTitle": true,                        // 但标题被隐藏了！
  "trafficLightPosition": { "x": 12, "y": 12 }
}
```

### TitleBar 组件 (`TitleBar.svelte`)
```html
<div class="titlebar" data-tauri-drag-region>
  <span>Qianlier — Traffic Inspector</span>   <!-- HTML 标题文字 -->
  <div data-tauri-drag-region="false">         <!-- 按钮区域不可拖拽 -->
    <!-- 主题切换 + 设置按钮 -->
  </div>
</div>
```

### TitleBar CSS (`app.css`)
```css
.titlebar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 36px;
  border-bottom: 1px solid var(--border);
  padding: 0 12px;
  user-select: none;
}
```

## 根因分析

### 问题 1：原生标题被隐藏
- `hiddenTitle: true` 导致 Tauri 不显示原生窗口标题
- HTML 中的标题文字只是视觉文字，不是原生标题
- 用户要求使用 Tauri 原生 API 设置标题

### 问题 2：窗口无法拖动
- `data-tauri-drag-region` 属性已放置在 `.titlebar` div 上
- 但 macOS `titleBarStyle: "Overlay"` 模式下，Tauri 需要 webview 内容区域配合实现拖拽
- 可能的原因：
  - 标题栏高度 36px 不足，原生拖拽区域被红绿灯按钮占据 (trafficLightPosition: y=12, 按钮本身 12px 高，占用了 12-24px 区域)
  - `data-tauri-drag-region` 在某些 Tauri 2 版本中需要特定的 CSS 配合（如 `-webkit-app-region: drag`）

## 修复方案

### 1. 启用原生窗口标题 (`tauri.conf.json`)

将 `hiddenTitle` 从 `true` 改为 `false`：

```json
{
  "title": "Qianlier — Traffic Inspector",
  "titleBarStyle": "Overlay",
  "hiddenTitle": false,           // ← 改为 false
  "trafficLightPosition": { "x": 12, "y": 12 }
}
```

这样 Tauri 会在窗口左上角显示原生标题文字（位于红绿灯按钮右侧）。

同时**删除 TitleBar.svelte 中 HTML 标题文字**的 `<span>`，避免重复显示。

### 2. 通过 Rust API 动态设置标题 (`lib.rs`)

在 `lib.rs` 的 `setup` 回调中，通过 `app.get_window("main")` 获取窗口句柄，调用 `set_title()` 设置标题：

```rust
.setup(|app| {
    setup::init_app(app)?;
    // Set native window title
    if let Some(window) = app.get_window("main") {
        let _ = window.set_title("Qianlier — Traffic Inspector");
    }
    Ok(())
})
```

这确保标题由 Tauri 原生 API 设置，而非依赖 HTML 模拟。

### 3. 修复窗口拖拽

#### 方案：确保 drag region 覆盖充足区域

修改 `app.css` 中的 `.titlebar` 样式，添加显式的拖拽区域声明：

```css
.titlebar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 38px;          /* 增加 2px 确保覆盖红绿灯按钮区域 */
  padding: 0 12px;
  padding-left: 80px;    /* 左侧留空给红绿灯按钮 + 标题文字 */
  border-bottom: 1px solid var(--border);
  user-select: none;
  -webkit-user-select: none;
}
```

同时确保 `data-tauri-drag-region` 覆盖的 HTML 元素没有 `pointer-events: none` 阻止点击事件。

#### 更新 `TitleBar.svelte`：

移除 HTML 标题文字，只保留右侧操作按钮，整个 titlebar 作为拖拽区域：

```html
<div class="titlebar" data-tauri-drag-region>
  <!-- 标题由系统原生标题栏显示，此处不重复 -->
  <div class="title-actions" data-tauri-drag-region="false">
    <button class="icon-button" aria-label="Toggle theme" onclick={toggleTheme}>◐</button>
    <button class="icon-button" aria-label="Settings" onclick={onsettings}>⚙</button>
  </div>
</div>
```

## 涉及文件

| 文件 | 改动 |
|------|------|
| [src-tauri/tauri.conf.json](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/tauri.conf.json) | `hiddenTitle: false` + 调整 `trafficLightPosition` |
| [src-tauri/src/lib.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/lib.rs) | setup 中通过 `window.set_title()` 设置原生标题 |
| [src/lib/components/TitleBar.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/TitleBar.svelte) | 删除 HTML 标题文字 span，保留按钮 + drag-region |
| [src/app.css](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/app.css) | `.titlebar` 增加高度至 38px，添加 `padding-left: 80px`，添加 `-webkit-user-select` |

## 验证方法

1. `pnpm build` — 前端构建 0 错误
2. `cargo check --lib -p qianlier` — Rust 编译 0 错误
3. `cargo tauri dev` — 启动后验证：
   - [ ] 窗口标题栏显示原生标题 "Qianlier — Traffic Inspector"
   - [ ] 标题栏区域可拖动窗口
   - [ ] 右侧按钮（主题切换、设置）不可拖动，点击正常
   - [ ] 无重复标题文字
