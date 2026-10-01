# Qianlier App Icon Proposals

本目录是 Qianlier App Icon 整体优化的评审稿。三套方案共享同一核心符号：雷达耳 / 接收站、信号馈源点、两条信号波、支撑杆与底座。

## 方案

| 方案 | 文件 | 特征 | 适用判断 |
|---|---|---|---|
| 简洁风 | `minimal-app.svg` / `minimal-symbol.svg` | 浅色底、单线宽、低装饰、黑白对比 | 小尺寸最稳，适合 Linux、Windows、工具型界面 |
| 科技风 | `tech-app.svg` / `tech-symbol.svg` | 深色网格、扫描线、青绿霓虹、发光效果 | 最直接表达抓包、监听、实时流量 |
| 高美感 | `aesthetic-app.svg` / `aesthetic-symbol.svg` | 极光玻璃、珍珠馈源、柔和景深与层次 | 延续现有品牌，适合 macOS/iOS/Android 主图标 |

推荐以“高美感”作为主 App Icon，吸收科技风的扫描语义，并统一使用简洁风的单色 Tray/Notification 标识。

## 场景拆分

| 场景 | 资源策略 |
|---|---|
| macOS Dock | 使用透明外层的圆角矩形图标；保持与 Big Sur 之后 macOS 图标网格一致，主图形约占画布 62%–70%。 |
| macOS Tray | 不使用彩色背景；使用 Alpha-only template image，由系统自动适配明暗外观。 |
| Windows Desktop / Taskbar | 输出多尺寸 ICO，建议包含 16、24、32、48、64、128、256；24px 以下减少信号波细节。 |
| Windows Tiles / Store | Square Logo 使用简化符号；深色或浅色背景需保证 4.5:1 以上对比。 |
| Linux Desktop | 同时提供 SVG 与 32/64/128/256/512 PNG；透明圆角背景，桌面环境可自由裁切。 |
| Linux Tray | 使用 symbolic monochrome glyph，避免彩色 Tray 在不同主题中不可见。 |
| Android Launcher | Adaptive Icon 拆分为背景层和前景层；关键内容限制在中心约 66% 安全区内，系统可做圆形、圆角和视差裁切。 |
| Android Notification | 使用简化单色 glyph；优先保留盘形、支撑杆和一条信号波。 |
| iOS Home Screen | 输出无 Alpha、无透明边、不预切圆角的满幅方图；圆角由系统统一 Mask。 |
| iOS Notification | iOS 默认使用 App Icon；如使用自定义通知小图，使用无背景单色 glyph。 |
| About / Empty State | 使用透明 symbol，可根据界面主题改色，不再重复放置完整 App 背景。 |

## 平台安全区

- 桌面源画布：1024 × 1024，圆角矩形半径约 224，图形视觉中心略低于几何中心。
- iOS 源画布：1024 × 1024，背景必须铺满四边，不输出透明像素。
- Android 背景层：1024 × 1024，全幅出血；前景关键元素控制在中央约 672 × 672 内。
- Tray 源画布：24 × 24，实际笔画控制在约 18 × 16，保留上下左右像素余量。
- Notification 源画布：24 × 24，细节少于 Tray，避免 16px 实际显示时糊成一团。

## 选定后的落地步骤

1. 从三套方案中选定主风格，并确认是否需要融合局部元素。
2. 将选中的 `*-app.svg` 整理为唯一桌面源文件，生成 `icon.png`、`icon.ico`、`icon.icns`。
3. 生成满幅无圆角 iOS 源文件，再派生所有 `AppIcon-*.png`。
4. 生成 Android adaptive background / foreground，再派生各 `mipmap-*` 资源。
5. 用 `tray-template.svg` 生成 `tray-template.png`、`tray-template@2x.png`、`tray-template@3x.png`。
6. 更新真实图标后运行 `pnpm build`，并分别在 macOS Dock、Windows/Linux Tray、Android Launcher、iOS Home Screen 场景检查 16/24/32px 小尺寸。

## 预览

打开 `icon-system-preview.html` 可同时查看三套方案、场景资产和平台适配策略。
