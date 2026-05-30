<script setup>
import { useTrafficStore } from '@/stores/traffic'
import RecordItem from './RecordItem.vue'
import { ref } from 'vue'

const store = useTrafficStore()
const collapsedHosts = ref(new Set())
const collapsedPaths = ref(new Set())

function toggleHost(host) {
  const s = collapsedHosts.value
  s.has(host) ? s.delete(host) : s.add(host)
}
function togglePath(key) {
  const s = collapsedPaths.value
  s.has(key) ? s.delete(key) : s.add(key)
}
</script>
<template>
  <div class="records">
    <template v-for="node in store.treeData" :key="node.host">
      <div class="tree-host">
        <button class="tree-heading" @click="toggleHost(node.host)">
          <span class="chevron" :style="{ transform: collapsedHosts.has(node.host) ? 'rotate(-90deg)' : '' }">▾</span>
          <span class="label">{{ node.host }}</span>
          <span class="count">{{ node.count }}</span>
        </button>
        <div v-if="!collapsedHosts.has(node.host)" class="tree-children">
          <div v-for="grp in node.groups" :key="node.host + '/' + grp.segment" class="tree-host">
            <button class="tree-node" @click="togglePath(node.host + '/' + grp.segment)">
              <span class="chevron" :style="{ transform: collapsedPaths.has(node.host + '/' + grp.segment) ? 'rotate(-90deg)' : '' }">▾</span>
              <span class="label path-label">/{{ grp.segment }}</span>
              <span class="count">{{ grp.count }}</span>
            </button>
            <div v-if="!collapsedPaths.has(node.host + '/' + grp.segment)" class="tree-children">
              <RecordItem v-for="r in grp.records" :key="r.id" :record="r" :compact="true" />
            </div>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.records { min-height: 0; overflow: auto; }
.tree-host { border-bottom: 1px solid rgba(255,255,255,0.04); }
.tree-heading, .tree-node {
  width: 100%; display: flex; align-items: center; gap: 7px; min-height: 30px;
  border: 0; background: transparent; color: inherit; text-align: left; cursor: pointer;
}
.tree-heading { padding: 6px 10px; }
.tree-node { padding: 4px 10px 4px 28px; }
.tree-heading:hover, .tree-node:hover { background: rgba(255,255,255,0.045); }
.chevron { width: 14px; color: var(--text-dim); transition: transform 0.14s; font-size: 11px; }
.label { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.path-label { color: var(--text-muted); font-family: var(--mono); }
.count { color: var(--text-dim); background: var(--panel-raised); border-radius: 999px; padding: 1px 7px; font-size: 10px; }
.tree-children { display: block; }
</style>
