<script setup>
import { useTrafficStore } from '@/stores/traffic'
import MethodBadge from '@/components/shared/MethodBadge.vue'
import StatusBadge from '@/components/shared/StatusBadge.vue'

const store = useTrafficStore()
</script>
<template>
  <div class="request-header">
    <template v-if="store.selectedRecord">
      <MethodBadge :method="store.selectedRecord.method" />
      <span class="url">{{ store.selectedRecord.url }}</span>
      <StatusBadge :code="store.selectedRecord.status" />
      <span v-if="store.selectedRecord.tls" class="lock">🔒</span>
      <span class="dur">{{ store.selectedRecord.duration }}ms</span>
      <button class="btn" @click="store.showToast('cURL copied')">⌘ cURL</button>
      <button class="btn" @click="store.showToast('Replay started')">↺ Replay</button>
    </template>
    <span v-else class="url">Select a record to view details</span>
  </div>
</template>

<style scoped>
.request-header {
  min-width: 0; display: flex; align-items: center; gap: 10px;
  padding: 9px 12px; background: var(--panel); border-bottom: 1px solid var(--border);
}
.url { flex: 1; min-width: 0; overflow: hidden; color: var(--text); font-family: var(--mono); text-overflow: ellipsis; white-space: nowrap; }
.lock { font-size: 12px; }
.dur { color: var(--text-dim); font-family: var(--mono); font-size: 10px; white-space: nowrap; }
.btn {
  height: 28px; display: inline-flex; align-items: center; gap: 5px;
  padding: 0 10px; border: 1px solid var(--border); border-radius: 6px;
  background: var(--panel-raised); color: var(--text); cursor: pointer; font-size: 12px; white-space: nowrap;
}
.btn:hover { background: var(--panel-soft); }
</style>
