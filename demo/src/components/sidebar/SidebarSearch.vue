<script setup>
import { useTrafficStore } from '@/stores/traffic'
const store = useTrafficStore()
</script>
<template>
  <label class="search-bar">
    <span class="icon">⌕</span>
    <input type="search" placeholder="Filter host, path, status..."
      :value="store.query" @input="store.setQuery($event.target.value)" />
  </label>
</template>

<style scoped>
.search-bar {
  display: flex; align-items: center; gap: 8px; padding: 0 10px;
  height: 30px; margin: 6px 8px; border: 1px solid var(--border);
  border-radius: 6px; background: var(--panel-raised);
}
.icon { font-size: 14px; color: var(--text-dim); }
input { flex: 1; border: 0; outline: 0; background: transparent; color: var(--text); font-size: 12px; }
input::placeholder { color: var(--text-dim); }
</style>
