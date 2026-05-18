# Payload HTML 展示优化方案评估与实施计划

## 一、现状分析

### 当前 HTML 处理流程

```
网络流量 → proxy handler 拦截 → BodyRecord::from_bytes() → BodyContent::Text(html_string)
    → TrafficRecord → TrafficStore → PayloadPanel → ContentViewer
    → detect_content_type() 识别为 ContentType::Html
    → format_content() 调用 escape_html() 转义 <>&"'
    → render_formatted_content() 以等宽字体显示转义后的纯文本
```

### 关键文件

| 文件 | 角色 |
|------|------|
| `app/qianlier/src/ui/content/content_viewer.rs` | 内容类型检测、格式化、渲染（**核心修改文件**） |
| `app/qianlier/src/ui/content/payload_tab.rs` | Payload 面板 UI 布局（**需小幅修改**） |
| `app/qianlier/Cargo.toml` | 依赖声明（**已启用 webview feature**） |
| `crates/proxy/src/record.rs` | 数据模型（**无需修改**） |

### 关键发现

- **`gpui-component` 的 `webview` feature 已在 `Cargo.toml` 中启用**（`features = ["webview"]`）
- 底层 WebView 库 `lb-wry`（基于 wry）及其依赖（`webview2-com` 等）**已编译进项目**
- 但当前代码中**没有任何地方使用 webview 组件**，属于预留但未使用的功能
- 当前 HTML 被 `escape_html()` 转义后以纯文本显示，用户体验等同于查看源代码

---

## 二、实现方案评估

### 方案 A：gpui-component WebView 内嵌渲染（✅ 推荐）

利用已编译的 `gpui-component` webview 组件，在 Payload 面板中内嵌 WebView 直接渲染 HTML。

**优点：**
- 真正的 HTML/CSS/JS 渲染能力（macOS 使用 WebKit，等同于 Safari 引擎）
- 依赖已就绪：`lb-wry` 已编译，无需新增依赖
- 代码改动量小：主要修改 `content_viewer.rs` 的渲染部分
- 安全性好：可限制 WebView 不发起网络请求（沙箱模式）
- 用户体验最佳：看到的是渲染后的网页效果

**缺点：**
- WebView 实例有一定内存开销（每个面板约 20-50MB）
- 需要在切换记录时正确管理 WebView 生命周期（创建/销毁/复用）
- `gpui-component@0.5.1` 的 webview API 需要调研确认具体用法

**实现复杂度：中等**

---

### 方案 B：HTML 源码语法高亮（使用 tree-sitter-html）

使用项目中已有的 `tree-sitter-html = "0.23"` 对 HTML 源码进行语法高亮展示。

**优点：**
- tree-sitter-html 已在项目依赖中，无需新增
- 纯 GPUI 原生渲染，无内存开销
- 不对架构产生影响

**缺点：**
- **不是真正的 HTML 渲染**，用户仍然看到的是源代码
- 仅比当前的 escaped text 多了色彩标记（标签、属性、文本等颜色不同）
- 用户体验提升有限：仍然无法看到渲染后的网页效果

**实现复杂度：低**

---

### 方案 C：外部浏览器打开

添加"在浏览器中打开"按钮，将 HTML 内容写入临时文件并在系统默认浏览器中打开。

**优点：**
- 实现最简单
- 完整浏览器渲染体验
- 零内存开销

**缺点：**
- 用户体验割裂：离开应用界面
- 无法在当前面板中直接预览
- 临时文件管理复杂
- 不适合快速浏览大量请求/响应的场景

**实现复杂度：低**

---

### 方案 D：HTML-to-Text 简化渲染

解析 HTML DOM 树，提取文本内容并结构化展示（类似 Reader Mode）。

**优点：**
- 纯 GPUI 渲染，无 WebView 开销
- 可展示 HTML 的文本语义结构

**缺点：**
- 无法展示 CSS 样式、布局、图片等视觉元素
- 需要实现完整的 HTML 解析和 GPUI 元素映射
- 开发工作量巨大，效果远不如 WebView

**实现复杂度：非常高**

---

## 三、推荐方案：方案 A（gpui-component WebView）+ 保留方案 B 作为源码查看

### 整体设计

在 Payload 面板的 HTML 内容区域，新增一个 **"Preview / Source" 切换按钮**，支持两种模式：

1. **Preview 模式（默认）**：使用 `gpui-component` WebView 渲染 HTML
2. **Source 模式**：显示 HTML 源码（现有 escape_text 或 tree-sitter 语法高亮）

同时保留现有的 **Auto / Raw / Hex** 按钮体系不变，HTML Preview 作为 Auto 模式下的默认行为。

### 数据流变更

```
before:
  BodyContent::Text → format_content() → FormattedContent::Html { escaped, size }
      → render_formatted_content() → monospace div with escaped_text

after:
  BodyContent::Text → format_content() → FormattedContent::Html { raw_html, size }
      → render_formatted_content() → 
          if mode == Preview: WebView element loading raw_html
          if mode == Source: monospace div with raw_html (可选 tree-sitter 高亮)
```

---

## 四、实施步骤

### Step 1：调研 gpui-component webview API

- 查找 `gpui-component@0.5.1` 中 webview 相关的公开类型和组件
- 确认 WebView 组件的创建方式、生命周期管理 API
- 确认如何在 GPUI 的 `impl IntoElement` 中使用 WebView
- 确认是否支持 `load_html()` 方法直接加载 HTML 字符串
- 输出调研结论，如 API 不可用则回退到方案 B

### Step 2：修改 `FormattedContent::Html` 数据结构

**文件：** `app/qianlier/src/ui/content/content_viewer.rs`

- 将 `Html { escaped: String, size: usize }` 改为 `Html { raw: String, size: usize }`
- 修改 `format_content()` 中的 HTML 分支：不再调用 `escape_html()`，直接保存原始 HTML
- 同步修改 `raw_bytes_from_formatted()` 中对 Html 的引用（`escaped` → `raw`）

### Step 3：新增 HTML 查看模式（Preview/Source）

**文件：** `app/qianlier/src/ui/content/payload_tab.rs`

- 在 `ViewerMode` 枚举或新增 `HtmlViewerMode` 中增加 `Preview` / `Source` 变体
- 在 Response 区域添加 "Preview" / "Source" 切换按钮（仅当内容类型为 HTML 时显示）
- 修改 `render_content_area()` 方法，在 Preview 模式下调用 WebView 渲染

### Step 4：实现 WebView 渲染

**文件：** `app/qianlier/src/ui/content/content_viewer.rs`

- 在 `render_formatted_content()` 的 `FormattedContent::Html` 分支中：
  - Preview 模式：创建 WebView，调用 `load_html(html_string)` 加载 HTML
  - Source 模式：保持现有纯文本显示（可选加上 tree-sitter 语法高亮）
- 处理 WebView 生命周期：在 PayloadPanel 的 `set_record()` 中销毁旧 WebView

### Step 5：安全加固

- 限制 WebView 不发起外部网络请求（防止 CSRF/信息泄露）
- 禁用 JavaScript（可选，根据需求决定是否作为可配置项）
- 设置 Content Security Policy 限制资源加载

### Step 6：测试验证

- 测试基本 HTML 页面渲染（含 CSS、图片、链接）
- 测试大型 HTML 页面的性能表现
- 测试快速切换记录时的 WebView 生命周期管理
- 测试 Source 模式切换的稳定性
- 测试与现有 Auto/Raw/Hex 模式的兼容性

---

## 五、风险与注意事项

| 风险 | 缓解措施 |
|------|---------|
| gpui-component webview API 不可用或不稳定 | 提前调研，如不可用则降级到方案 B（tree-sitter 高亮） |
| WebView 内存泄漏（切换记录未正确销毁） | 在 `set_record()` 中显式销毁旧实例；考虑 WebView 复用池 |
| 恶意 HTML 内容（XSS、超大页面） | 禁用 JS、限制资源加载、设置最大渲染尺寸 |
| macOS/Linux/Windows 平台差异 | `lb-wry` 已处理跨平台，macOS 用 WKWebView，需确认各平台行为一致 |

---

## 六、文件变更清单

| 文件 | 变更类型 | 说明 |
|------|---------|------|
| `app/qianlier/src/ui/content/content_viewer.rs` | **修改** | FormattedContent::Html 结构变更；render_formatted_content 新增 WebView 分支 |
| `app/qianlier/src/ui/content/payload_tab.rs` | **修改** | 新增 Preview/Source 切换按钮；WebView 生命周期管理 |
| `app/qianlier/Cargo.toml` | **无需修改** | webview feature 已启用 |

---

## 七、预期效果

- **Before**：HTML 内容以转义后的纯文本显示，用户看到的是 `&lt;html&gt;&lt;body&gt;...`
- **After（Preview 模式）**：HTML 内容以 WebView 渲染，用户看到的是完整的网页效果（带 CSS 样式、布局、图片等）
- **After（Source 模式）**：HTML 源码以可读形式展示，满足需要查看原始代码的场景
