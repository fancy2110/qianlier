<script setup>
import { useTrafficStore } from '@/stores/traffic'
const store = useTrafficStore()
</script>
<template>
  <div class="view-row">
    <div class="segmented">
      <button class="segment" :class="{ active: store.view === 'list' }" @click="store.setView('list')">☰ List</button>
      <button class="segment" :class="{ active: store.view === 'tree' }" @click="store.setView('tree')">⊞ Tree</button>
    </div>
  </div>
</template>

<style scoped>
.view-row { padding: 6px 8px; border-bottom: 1px solid var(--border); }
.segmented {
  display: flex; align-items: center; padding: 2px; height: 28px; width: 100%;
  border: 1px solid var(--border); border-radius: 6px; background: var(--panel-raised);
}
.segment {
  flex: 1; height: 22px; min-width: 0; border: 0; border-radius: 4px;
  background: transparent; color: var(--text-muted); cursor: pointer; font-size: 12px;
}
.segment.active { background: var(--blue); color: white; font-weight: 700; }
</style>
