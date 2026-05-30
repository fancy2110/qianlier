<script setup>
import { useTrafficStore } from '@/stores/traffic'
import MethodBadge from '@/components/shared/MethodBadge.vue'
import StatusBadge from '@/components/shared/StatusBadge.vue'

const props = defineProps({ record: Object, compact: Boolean })
const store = useTrafficStore()

function fmt(ms) { return ms >= 1000 ? (ms / 1000).toFixed(1) + 's' : ms + 'ms' }
function selectRecord() { store.select(props.record.id) }
function onContextMenu(e) {
  e.preventDefault()
  store.openContextMenu(props.record.id, e.clientX, e.clientY)
}
</script>
<template>
  <div v-if="compact" class="tree-leaf" :class="{ selected: store.selectedId === record.id }"
    @click="selectRecord" @contextmenu="onContextMenu">
    <MethodBadge :method="record.method" />
    <span class="path-label">{{ record.path }}</span>
    <StatusBadge :code="record.status" />
    <span v-if="record.tls" class="lock">🔒</span>
    <span class="duration">{{ fmt(record.duration) }}</span>
  </div>
  <button v-else class="list-row" :class="{ selected: store.selectedId === record.id }"
    @click="selectRecord" @contextmenu="onContextMenu">
    <MethodBadge :method="record.method" />
    <span class="main">
      <span class="host">{{ record.host }}</span>
      <span class="path">{{ record.path }}</span>
    </span>
    <span class="meta">
      <StatusBadge :code="record.status" />
      <span class="duration">{{ fmt(record.duration) }}</span>
    </span>
  </button>
</template>

<style scoped>
/* List */
.list-row {
  width: 100%; min-height: 44px; display: grid;
  grid-template-columns: 42px 1fr 58px; align-items: center; gap: 8px;
  padding: 7px 10px; border: 0; border-bottom: 1px solid rgba(255,255,255,0.035);
  background: transparent; color: inherit; text-align: left; cursor: pointer;
}
.list-row:hover { background: rgba(255,255,255,0.045); }
.list-row.selected { background: rgba(79,140,255,0.15); box-shadow: inset 2px 0 0 var(--blue); }
.main { min-width: 0; }
.host { display: block; overflow: hidden; color: var(--text); font-weight: 650; text-overflow: ellipsis; white-space: nowrap; }
.path { display: block; overflow: hidden; color: var(--text-muted); font-family: var(--mono); font-size: 11px; text-overflow: ellipsis; white-space: nowrap; }
.meta { display: grid; justify-items: end; gap: 2px; }

/* Tree */
.tree-leaf {
  width: 100%; min-height: 36px; display: flex; align-items: center; gap: 7px;
  padding: 5px 10px 5px 42px; border: 0; background: transparent; color: inherit; cursor: pointer;
}
.tree-leaf:hover { background: rgba(255,255,255,0.045); }
.tree-leaf.selected { background: rgba(79,140,255,0.15); box-shadow: inset 2px 0 0 var(--blue); }
.path-label { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-muted); font-family: var(--mono); }
.lock { font-size: 12px; line-height: 1; }
.duration { color: var(--text-dim); font-family: var(--mono); font-size: 10px; white-space: nowrap; }
</style>
