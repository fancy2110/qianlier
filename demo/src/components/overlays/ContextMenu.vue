<script setup>
import { useTrafficStore } from '@/stores/traffic'
import { computed } from 'vue'

const store = useTrafficStore()

const style = computed(() => ({
  left: Math.min(store.contextMenu.x, window.innerWidth - 205) + 'px',
  top: Math.min(store.contextMenu.y, window.innerHeight - 140) + 'px'
}))

function focusHost() {
  const r = store.records.find(r => r.id === store.contextMenu.recordId)
  if (r) store.focusHost(r.host)
}
</script>
<template>
  <Teleport to="body">
    <div v-if="store.contextMenu.visible" class="backdrop" @click="store.closeContextMenu()">
      <div class="context-menu" :style="style" @click.stop>
        <button class="menu-item" @click="store.showToast('URL copied'); store.closeContextMenu()">⌕ Copy URL</button>
        <button class="menu-item" @click="store.showToast('cURL copied'); store.closeContextMenu()">⌘ Copy cURL</button>
        <button class="menu-item" @click="focusHost()">⊕ Focus Host</button>
        <button class="menu-item" @click="store.showToast('HAR exported'); store.closeContextMenu()">↓ Export HAR</button>
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.backdrop { position: fixed; inset: 0; z-index: 20; }
.context-menu {
  position: fixed; width: 190px; padding: 5px;
  border: 1px solid var(--border); border-radius: 6px;
  background: var(--panel-raised); box-shadow: 0 18px 40px rgba(0,0,0,0.45);
}
.menu-item {
  width: 100%; height: 30px; display: flex; align-items: center; gap: 8px;
  padding: 0 8px; border: 0; border-radius: 4px;
  background: transparent; color: var(--text); cursor: pointer; font-size: 12px;
}
.menu-item:hover { background: var(--panel-soft); }
</style>
