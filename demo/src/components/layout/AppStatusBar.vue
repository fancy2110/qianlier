<script setup>
import { useTrafficStore } from '@/stores/traffic'
import { computed } from 'vue'

const store = useTrafficStore()

function fmt(b) {
  if (b >= 1048576) return `${(b / 1048576).toFixed(1)}MB`
  if (b >= 1024) return `${(b / 1024).toFixed(1)}KB`
  return `${b}B`
}

const traffic = computed(() => {
  const s = store.totalSize
  return `↑ ${fmt(Math.round(s * 0.32))} ↓ ${fmt(s)}`
})
</script>
<template>
  <footer class="statusbar">
    <span class="live-dot" :class="{ idle: !store.running }"></span>
    <strong>{{ store.running ? '● Running' : '○ Idle' }}</strong>
    <span class="sep">|</span>
    <span>{{ store.filteredRecords.length }} {{ store.filteredRecords.length === 1 ? 'request' : 'requests' }}</span>
    <span class="sep">|</span>
    <span>{{ traffic }}</span>
    <span class="spacer"></span>
    <span>Avg {{ store.avgDuration }}ms</span>
  </footer>
</template>

<style scoped>
.statusbar {
  display: flex; align-items: center; gap: 12px; padding: 0 10px; height: 28px;
  background: var(--panel); border-top: 1px solid var(--border);
  color: var(--text-muted); font-size: 12px; white-space: nowrap;
}
.spacer { flex: 1; }
.sep { color: var(--text-dim); }
.live-dot {
  width: 7px; height: 7px; border-radius: 50%; background: var(--green);
  box-shadow: 0 0 8px rgba(53,208,127,0.6);
}
.live-dot.idle { background: var(--text-dim); box-shadow: none; }
</style>
