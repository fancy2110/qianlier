<script setup>
import { useTrafficStore, TABS } from '@/stores/traffic'
const store = useTrafficStore()
</script>
<template>
  <nav class="tabs">
    <button v-for="t in TABS" :key="t"
      class="tab" :class="{ active: store.activeTab === t }"
      @click="store.setTab(t)">{{ t }}</button>
  </nav>
</template>

<style scoped>
.tabs { display: flex; gap: 2px; overflow-x: auto; background: var(--panel); border-bottom: 1px solid var(--border); padding: 0 6px; }
.tab {
  height: 36px; display: inline-flex; align-items: center; padding: 0 12px;
  border: 0; border-bottom: 2px solid transparent; background: transparent;
  color: var(--text-muted); cursor: pointer; white-space: nowrap; font-size: 12px;
}
.tab:hover { color: var(--text); }
.tab.active { color: var(--blue); border-bottom-color: var(--blue); font-weight: 700; }
</style>
