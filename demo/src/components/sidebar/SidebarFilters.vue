<script setup>
import { useTrafficStore } from '@/stores/traffic'
const store = useTrafficStore()
const chips = [
  { filter: 'all', label: 'All' },
  { filter: '2', label: '2xx' },
  { filter: '3', label: '3xx' },
  { filter: '4', label: '4xx' },
  { filter: '5', label: '5xx' },
  { filter: 'https', label: '🔒' },
]
</script>
<template>
  <div class="filter-row">
    <button v-for="c in chips" :key="c.filter"
      class="chip" :class="{ active: store.filter === c.filter }"
      @click="store.setFilter(c.filter)">{{ c.label }}</button>
  </div>
</template>

<style scoped>
.filter-row { display: flex; gap: 4px; flex-wrap: wrap; padding: 6px 8px; border-bottom: 1px solid var(--border); }
.chip {
  height: 24px; padding: 0 8px; border: 0; border-radius: 4px;
  background: transparent; color: var(--text-muted); cursor: pointer; font-size: 12px;
}
.chip:hover { background: var(--panel-raised); color: var(--text); }
.chip.active { background: var(--blue); color: white; font-weight: 700; }
</style>
