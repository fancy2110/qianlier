# Qianlier — Agent Coding Rules

> 适用于 Tauri 2 + Svelte 5 + Zustand + Tailwind CSS 4 技术栈

---

## 技术栈速查

| 层 | 技术 | 关键 API |
|---|------|---------|
| 桌面壳 | Tauri 2 | `#[tauri::command]`, `State<'_, AppState>`, `app.get_webview_window("main")`, `emit/listen` |
| 前端 UI | Svelte 5 | `$state()`, `$derived()`, `$effect()`, `$props()`, `onMount/onDestroy` |
| 状态管理 | Zustand v5 (vanilla) | `createStore()`, `subscribe()`, `getState()`, `set()` |
| 样式 | Tailwind CSS 4 | `@theme {}`, `@import "tailwindcss"`, CSS 变量 `var(--color-*)` |
| IPC | Tauri invoke/listen | `invoke<T>('command', { args })`, `listen<T>('event', cb)` |
| 包管理 | pnpm | `pnpm dev`, `pnpm build` |

---

## Rust 后端规则

### Tauri Command 注册

```rust
// 命令定义 (commands/proxy.rs)
#[tauri::command]
pub async fn start_proxy(state: State<'_, AppState>) -> Result<(), String> {
    let mut service = state.service.lock().await;
    let settings = state.settings.lock().await;
    service.connect(&settings).map_err(|e| e.to_string())
}

// 命令注册 (lib.rs)
.invoke_handler(tauri::generate_handler![
    commands::proxy::start_proxy,
    commands::proxy::stop_proxy,
    // ...
])
```

### 项目结构

```
src-tauri/src/
├── lib.rs          # Builder + invoke_handler 注册
├── main.rs         # 入口
├── state.rs        # AppState { traffic_store, service, settings, traffic_tx }
├── setup.rs        # init_app(): 创建 channels → AppState → relay tasks
├── settings.rs     # DaoSettings (load/save ~/.qianlier/dao_settings.json)
├── commands/       # 每个模块对应一组 IPC 命令
│   ├── mod.rs, proxy.rs, traffic.rs, settings.rs, pcap.rs, vpn.rs
├── model/
│   ├── mod.rs, traffic.rs    # TrafficStore, TrafficRecord, TrafficFilter
└── service/
    ├── mod.rs     # Service (connect/disconnect/status), ServiceStatus
    ├── agent.rs   # NetAgent trait
    ├── proxy.rs   # ProxyService (MITM proxy via crates/proxy)
    ├── pcap.rs    # PcapService (packet capture via pcap crate)
    └── vpn.rs     # VpnService (stub)
```

### 禁止事项

- **禁止使用 `unwrap()`** — 使用 `map_err(|e| e.to_string())` 或 `anyhow::Context`
- **禁止 `let _ = sender.send(...)`** — 使用 `.ok()` 显式忽略或 `.log_err()`
- **禁止 `unsafe`** — 所有数据结构均为 `Send + Sync`，无需手动 unsafe impl
- **禁止在 `setup.rs` 回调中 panic** — 错误应传播为 `Result<(), Box<dyn Error>>`

---

## Svelte 5 前端规则

### Runes 速查

```svelte
<script>
  // ≡ reactive state
  let count = $state(0);
  let obj = $state({ x: 1 });

  // ≡ computed (auto-tracked)
  let doubled = $derived(count * 2);
  let heavy = $derived.by(() => expensiveCalc(count));

  // ≡ side effects (auto-cleanup on destroy)
  $effect(() => {
    console.log('count changed:', count);
    return () => console.log('cleanup');  // optional
  });

  // ≡ component props
  let { title, onclose }: { title: string; onclose?: () => void } = $props();
</script>
```

### Zustand Store 集成模式 (MANDATORY)

```svelte
<script>
  import { onDestroy } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';

  // Step 1: Initialize $state from store snapshot
  let records = $state(trafficStore.getState().records);
  let selectedId = $state(trafficStore.getState().selectedId);

  // Step 2: Subscribe — store unsubscribe for cleanup
  const unsub = trafficStore.subscribe((s) => {
    records = s.records;
    selectedId = s.selectedId;
  });

  // Step 3: ALWAYS cleanup on destroy
  onDestroy(() => unsub());
</script>
```

**禁止**：直接 `$derived(trafficStore.getState().xxx)` — 这只取一次快照，不会跟踪 store 变化。

### 竞态条件防御

`$effect` 中发起异步请求时，使用版本号防止旧响应覆盖新响应：

```svelte
let version = $state(0);

$effect(() => {
  const id = selectedId;
  const v = ++version;  // mark current version
  invoke('get_traffic_detail', { id }).then(d => {
    if (v === version) detail = d;  // only apply if still latest
  });
});
```

---

## IPC 类型安全

| Rust 类型 | TypeScript 对应 |
|----------|----------------|
| `ServiceStatus` (enum) | `'Idle' \| 'Starting' \| 'Running' \| 'Stopping' \| 'Failed'` |
| `TrafficRecord` (struct) | `TrafficRecord` interface in `src/lib/types/traffic.ts` |
| `DaoSettings` (struct) | `DaoSettings` interface in `src/lib/types/settings.ts` |
| `NetworkMode` (enum) | `'proxy' \| 'pcap' \| 'vpn'` |

**规则**：前后端类型必须同步。修改 Rust struct 时同时更新对应的 TypeScript interface。

---

## 构建与验证

```bash
# Rust 检查
cargo check --lib -p qianlier

# 前端构建
pnpm build

# 完整启动
cargo tauri dev

# Rust lint + fmt
cargo clippy --lib -p qianlier
cargo fmt --all -- --check
```

---

## 代码质量约定

1. **命名**：组件 PascalCase (`SessionList.svelte`), stores camelCase (`trafficStore.ts`), CSS 类 kebab-case
2. **Store 操作**：通过 store 封装方法（如 `trafficStore.getState().selectRecord(id)`），禁止组件直接 `setState()`
3. **错误处理**：前端 `invoke` 调用必须 try/catch；后端命令返回 `Result<_, String>`
4. **无死代码**：删除未使用的 imports、变量、函数
5. **订阅清理**：所有 `store.subscribe()` 必须在 `onDestroy` 中 `unsubscribe()`
