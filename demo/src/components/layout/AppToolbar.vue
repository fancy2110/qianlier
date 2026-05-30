<script setup>
import { useTrafficStore } from '@/stores/traffic'

const store = useTrafficStore()
const modes = ['Proxy', 'PCAP', 'VPN']
</script>
<template>
  <div class="toolbar">
    <div class="segmented">
      <button v-for="m in modes" :key="m"
        class="segment" :class="{ active: store.mode === m }"
        @click="store.setMode(m); store.showToast(`${m} mode selected`)">{{ m }}</button>
    </div>
    <div class="spacer"></div>
    <button class="btn primary" @click="store.toggleRunning()">
      <template v-if="store.running"><span class="dot">●</span> Running</template>
      <template v-else>▶ Start</template>
    </button>
    <button class="btn" @click="store.stop(); store.showToast('Capture paused')">⏸ Pause</button>
  </div>
</template>

<style scoped>
.toolbar {
  display: flex; align-items: center; gap: 8px; padding: 0 12px; height: 46px;
  background: var(--panel); border-bottom: 1px solid var(--border);
}
.spacer { flex: 1; min-width: 8px; }
.segmented {
  display: inline-flex; align-items: center; padding: 2px; height: 30px;
  border: 1px solid var(--border); border-radius: 6px; background: var(--panel-raised);
}
.segment {
  height: 24px; min-width: 56px; padding: 0 10px; border: 0; border-radius: 4px;
  background: transparent; color: var(--text-muted); cursor: pointer; font-size: 12px;
}
.segment.active { background: var(--blue); color: white; font-weight: 700; }
.btn {
  height: 28px; display: inline-flex; align-items: center; gap: 5px;
  padding: 0 10px; border: 1px solid var(--border); border-radius: 6px;
  background: var(--panel-raised); color: var(--text); cursor: pointer; font-size: 12px;
}
.btn:hover { background: var(--panel-soft); }
.btn.primary { background: var(--blue); border-color: var(--blue); color: white; font-weight: 650; }
.btn.primary .dot { color: var(--green); }
</style>
