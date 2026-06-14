# Svelte 5 Skill (Frontend Components)

## Runes (Reactive Primitives)

| Rune | Purpose | Example |
|------|---------|---------|
| `$state(x)` | Reactive variable | `let count = $state(0)` |
| `$state.snapshot(x)` | Deep-snapshot reactive value | `$state.snapshot(arr)` |
| `$derived(expr)` | Computed value (auto-tracked) | `let doubled = $derived(count * 2)` |
| `$derived.by(fn)` | Computed with complex logic | `$derived.by(() => heavyCalc(data))` |
| `$effect(fn)` | Side effect (auto-cleanup) | `$effect(() => { document.title = title })` |
| `$effect.pre(fn)` | Effect before DOM update | `$effect.pre(() => { ... })` |
| `$props()` | Component props | `let { title, onclick } = $props()` |
| `$bindable()` | Two-way bindable prop | `let { value = $bindable(0) } = $props()` |
| `$host()` | Host element reference | `$host().style.background = 'red'` |

## Component Template

```svelte
<script lang="ts">
  import { onMount, onDestroy } from 'svelte';

  let { title, onclose }: { title: string; onclose?: () => void } = $props();

  let data = $state<string[]>([]);
  let loading = $state(false);

  onMount(async () => {
    loading = true;
    data = await fetchData();
    loading = false;
  });

  // Event handlers inline
  function handleClick() {
    onclose?.();
  }
</script>

{#if loading}
  <div>Loading...</div>
{:else}
  <ul>
    {#each data as item (item.id)}
      <li>{item.name}</li>
    {/each}
  </ul>
{/if}
```

## Zustand Store Integration (CRITICAL)

Always use `$state` + `subscribe` + `onDestroy`:

```svelte
import { onDestroy } from 'svelte';
import { myStore } from '$lib/stores/myStore';

let records = $state(myStore.getState().records);
let selectedId = $state(myStore.getState().selectedId);

const unsub = myStore.subscribe((s) => {
  records = s.records;
  selectedId = s.selectedId;
});

onDestroy(() => unsub());
```

**NEVER**: `$derived(store.getState().xxx)` — this only reads once, not reactive.

## Race Condition Defense in $effect

```svelte
let version = $state(0);

$effect(() => {
  const id = selectedId;
  const v = ++version;
  invoke<T>('get_detail', { id }).then(d => {
    if (v === version) detail = d;  // discard stale responses
  });
});
```

## Styling

Two approaches allowed:
1. **Tailwind utility classes**: `class="flex items-center gap-2 px-3"`
2. **app.css custom classes**: `.titlebar { ... }` for complex/layout-critical styles

Use CSS custom properties: `var(--color-text)`, `var(--color-panel)`, `var(--radius)`, `var(--mono)`
