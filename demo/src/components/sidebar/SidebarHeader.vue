<script setup>
import { useTrafficStore } from '@/stores/traffic'
const store = useTrafficStore()
</script>
<template>
  <div class="sidebar-header">
    <span class="eyebrow">Requests</span>
    <span class="count">{{ store.filteredRecords.length }}</span>
    <div class="spacer"></div>
    <button class="clear-btn" @click="store.clearAll(); store.showToast('All records cleared')">✕ Clear</button>
  </div>
</template>

<style scoped>
.sidebar-header {
  display: flex; align-items: center; gap: 8px; padding: 7px 12px;
  border-bottom: 1px solid var(--border);
}
.eyebrow { color: var(--text-dim); text-transform: uppercase; font-size: 12px; font-weight: 800; letter-spacing: 0.08em; }
.count { color: var(--text-muted); background: var(--panel-raised); border-radius: 999px; padding: 2px 8px; font-size: 11px; }
.spacer { flex: 1; }
.clear-btn {
  height: 22px; padding: 0 7px; font-size: 11px; border: 1px solid transparent; border-radius: 6px;
  background: transparent; color: var(--red); cursor: pointer;
}
.clear-btn:hover { background: rgba(248,113,113,0.12); border-color: rgba(248,113,113,0.25); }
</style>
