# Zustand Skill (State Management with Svelte 5)

## Why Vanilla API

Use `zustand/vanilla` (NOT `zustand` which depends on React):

```ts
import { createStore } from 'zustand/vanilla';
```

## Store Definition Pattern

```ts
import { createStore } from 'zustand/vanilla';
import type { MyType } from '$lib/types/mine';

interface MyStore {
  items: MyType[];
  selectedId: string | null;
  loading: boolean;

  fetchItems: () => Promise<void>;
  selectItem: (id: string) => void;
}

export const myStore = createStore<MyStore>((set, get) => ({
  items: [],
  selectedId: null,
  loading: false,

  fetchItems: async () => {
    set({ loading: true });
    const items = await invoke<MyType[]>('list_items');
    set({ items, loading: false });
  },

  selectItem: (id) => set({ selectedId: id }),
}));
```

## Svelte Component Integration (MANDATORY PATTERN)

```svelte
<script lang="ts">
  import { onDestroy } from 'svelte';
  import { myStore } from '$lib/stores/myStore';

  // 1. Init from store snapshot
  let items = $state(myStore.getState().items);
  let selectedId = $state(myStore.getState().selectedId);

  // 2. Subscribe with cleanup
  const unsub = myStore.subscribe((s) => {
    items = s.items;
    selectedId = s.selectedId;
  });

  // 3. ALWAYS cleanup
  onDestroy(() => unsub());
</script>
```

## Anti-Patterns to Avoid

| DON'T | WHY | DO INSTEAD |
|-------|-----|------------|
| `$derived(store.getState().x)` | Snapshot only, never updates | `$state` + `subscribe` |
| `$: value = store.getState().x` | Svelte 4 syntax, not reactive | `$state` + `subscribe` (Svelte 5) |
| Missing `onDestroy(unsub)` | Memory leak: callback lives forever | Always call `unsubscribe()` |
| `store.setState({ x })` from component | Breaks encapsulation | Add action methods to store |
| `any` types in store | Loses type safety | Define explicit interfaces |

## Tauri IPC in Stores

```ts
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

// In store actions:
fetchRecords: async () => {
  const records = await invoke<TrafficRecord[]>('get_traffic_records');
  set({ records });
},

// In store init / startListening:
startListening: async () => {
  const unlisten = await listen<TrafficRecord>('traffic-record', (event) => {
    const record = event.payload;
    set((s) => ({ records: [record, ...s.records] }));
  });
  set({ unlisten });
}
```

## Polling Pattern (for VPN status, etc.)

```ts
import { createStore } from 'zustand/vanilla';

interface PollingStore {
  data: Data | null;
  interval: ReturnType<typeof setInterval> | null;
  refresh: () => Promise<void>;
  startPolling: () => void;
  stopPolling: () => void;
}

export const pollingStore = createStore<PollingStore>((set, get) => ({
  data: null,
  interval: null,

  refresh: async () => {
    const data = await invoke<Data>('get_status');
    set({ data });
  },

  startPolling: () => {
    get().stopPolling();  // clear existing
    get().refresh();      // initial fetch
    const id = setInterval(() => get().refresh(), 3000);
    set({ interval: id });
  },

  stopPolling: () => {
    const { interval } = get();
    if (interval) clearInterval(interval);
    set({ interval: null });
  },
}));
```
