# Qianlier Project Rules

## Repository Layout (Current Architecture)

```
Qianlier/
├── src/                         # Svelte 5 Frontend (Tauri Webview)
│   ├── main.ts                  # Entry: mount(App, target)
│   ├── App.svelte               # Root layout: TitleBar/Toolbar/main/StatusBar
│   ├── app.css                  # Global styles + Tailwind @theme
│   └── lib/
│       ├── components/          # 25 Svelte components
│       │   ├── proxy/           # Proxy panel (SessionList/ContentTabs/DiffPanel + tabs/)
│       │   ├── pcap/            # Pcap panel
│       │   └── vpn/             # VPN panel
│       ├── stores/              # Zustand stores (traffic/service/settings/vpn)
│       └── types/               # TypeScript interfaces matching Rust structs
├── src-tauri/                   # Tauri 2 Rust Backend
│   └── src/
│       ├── lib.rs               # Builder + all IPC command registration
│       ├── commands/            # 5 modules × IPC commands (proxy/traffic/settings/pcap/vpn)
│       ├── service/             # Service orchestration + NetAgent trait + implementations
│       ├── model/               # TrafficStore + TrafficRecord
│       └── settings.rs          # DaoSettings persistence (~/.qianlier/)
├── crates/                      # Internal Rust libraries (proxy engine, settings, util)
├── app/qianlier/                # LEGACY: Old GPUI desktop app (not active)
├── demo/                        # LEGACY: Vue prototype (not active)
├── .trae/                       # AI config: project_rules, skills/, specs/, documents/
│   ├── skills/                  # AI Skills (tauri, svelte5, zustand, network, async)
│   ├── documents/               # Architecture plans & review reports
│   └── specs/                   # Completed specification documents
└── design-preview.html          # Design mockup (reference only, not used in production)
```

## Architecture: Data Flow

```
┌─ Svelte Component ───────┐
│  onMount → loadRecords()  │
│  $state + subscribe()     │
└──────┬────────────────────┘
       │ trafficStore.getState().loadRecords()
       │ → invoke('get_traffic_records')
       ▼
┌─ Tauri IPC ──────────────┐
│  commands/traffic.rs     │
│  State<AppState> → lock  │
└──────┬────────────────────┘
       │
       ▼
┌─ Service (mod.rs) ───────┐
│  connect() → factory_*() │
│  NetAgent trait impl     │
│  agent.start()           │
│  relay: agent_rx → tx    │
└──────┬────────────────────┘
       │ broadcast::Sender<TrafficRecord>
       ▼
┌─ setup.rs ───────────────┐
│  traffic_rx.recv()       │
│  app_handle.emit(...)    │
└──────┬────────────────────┘
       │ Tauri event "traffic-record"
       ▼
┌─ Svelte Component ───────┐
│  listen('traffic-record')│
│  store.addRecord(record) │
│  → UI updates reactively │
└──────────────────────────┘
```

## Key Coding Rules

### Rust
- [ ] All `#[tauri::command]` return `Result<T, String>`
- [ ] No `unwrap()` in production code — use `map_err(|e| e.to_string())`
- [ ] No `let _ = sender.send(...)` — use `.ok()` or `.log_err()`
- [ ] No `unsafe` blocks — all data structures are `Send + Sync`
- [ ] Always `.lock().await` on Mutex (never blocking `.lock().unwrap()`)

### Svelte 5
- [ ] All components use Svelte 5 runes (`$state/$derived/$effect/$props`)
- [ ] Store integration: `$state` init + `subscribe` + `onDestroy(unsub)` — **NEVER** `$derived(store.getState().x)`
- [ ] Async `$effect`: use version number to prevent stale response overwrite
- [ ] No direct `store.setState()` from components — use store action methods

### Stores
- [ ] Import from `zustand/vanilla` (NOT `zustand` which drags in React)
- [ ] Export action methods on store (don't expose `set`/`setState` directly)
- [ ] Tauri `invoke`/`listen` called inside store actions, not components

## Verification Commands

```bash
# Quick Rust check
cargo check --lib -p qianlier

# Frontend build
pnpm build

# Full dev server
cargo tauri dev
```
