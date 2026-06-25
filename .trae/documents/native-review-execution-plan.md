# Native Interaction Review — 执行计划

## 审计结果

| 优先级 | 任务数 | 状态 |
|--------|--------|------|
| **P0** | 4 | 全部确认存在 |
| **P1** | 14 | 全部确认存在 |
| **P2** | 4 | 需人机配合 |

---

## P0: 关键修复（立即执行）

### P0.1 Fix `serviceStore.setMode()` 发送不完整的 `DaoSettings`

**文件**: [serviceStore.ts](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/stores/serviceStore.ts#L56)

```ts
// 当前
await invoke('update_settings', { newSettings: { network_mode: mode } });  // 只传一个字段

// 修复: 新增专用命令 set_network_mode
await invoke('set_network_mode', { mode });
```

**后端**: 在 [lib.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/lib.rs) 注册 + [commands/settings.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/commands/settings.rs) 新增 `set_network_mode` 命令，只更新 mode 字段并保存。

### P0.2 按模式分派 `start()` — Toolbar vs 面板级参数

**文件**: [serviceStore.ts](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/stores/serviceStore.ts), [Toolbar.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/Toolbar.svelte)

- Proxy: Toolbar Start → `invoke('start_proxy')` ✓ (已在之前修复)
- PCAP: 需从 PCAP Panel 传入 `device` 参数，Toolbar Start 在 PCAP 模式应提示或禁用
- VPN: Toolbar Start → `invoke('start_vpn')` ✓

### P0.3 移除/实现未注册的前端命令

| 调用位置 | 命令 | 处理 |
|---------|------|------|
| [RecordHeader.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/RecordHeader.svelte#L51) | `invoke('copy_curl')` | 移除 — 已有 `navigator.clipboard` 实现 |
| [NotesTab.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/tabs/NotesTab.svelte#L52) | `invoke('update_traffic_notes')` | 实现后端命令 |
| [ContextMenu.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/ContextMenu.svelte#L47) | `invoke('export_har')` | 实现后端命令 |

### P0.4 处理 `setup.rs` 中 event emit silent failure

**文件**: [setup.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/setup.rs#L41)

```rust
// 当前
let _ = app_handle.emit("traffic-record", record);

// 修复
if let Err(e) = app_handle.emit("traffic-record", record) {
    tracing::debug!("Emit traffic-record failed: {}", e);
}
```

---

## P1: 原生功能替换（分批发）

### 第一批：Clipboard → Tauri Clipboard Plugin (P1)

| 文件 | 行号 | 替换 |
|------|------|------|
| [RecordHeader.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/RecordHeader.svelte#L48) | 48 | `navigator.clipboard.writeText()` → `writeText(curl)` from `@tauri-apps/plugin-clipboard-manager` |
| [ContextMenu.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/ContextMenu.svelte#L28) | 28 | 同上 |
| [ContextMenu.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/ContextMenu.svelte#L35) | 35 | 同上 |

需添加 `tauri-plugin-clipboard-manager` 依赖 + capabilities 声明。

### 第二批：Window Menu + System Tray + Global Shortcuts (P1)

- 安装插件: `tauri-plugin-global-shortcut`, `tauri-plugin-notification`
- 在 [lib.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/lib.rs) 中注册 plugin
- 实现 Window Menu 结构
- 实现 System Tray 入口

### 第三批：Dialog/Opener/Notification/Window State (P1)

- `tauri-plugin-dialog` — 文件保存/打开
- `tauri-plugin-opener` — 在 Finder 中显示
- `tauri-plugin-notification` — 后台通知
- `tauri-plugin-window-state` — 窗口位置/大小持久化

---

## 执行策略

由于 P0+P1 共 18 项，建议分 3 轮迭代：

| 轮次 | 内容 | 文件数 |
|------|------|--------|
| **Round 1** | P0.1 + P0.2 + P0.3 + P0.4 + 文档更新 | ~6 |
| **Round 2** | P1 Clipboard + Window Menu + System Tray + shortcuts | ~5 |
| **Round 3** | P1 Dialog/Opener/Notification/Window State + 空状态 | ~5 |

请确认执行 Round 1，或指定优先修复的范围。
