<script setup>
import { useTrafficStore } from '@/stores/traffic'
const store = useTrafficStore()
</script>
<template>
  <Teleport to="body">
    <div class="toast-container">
      <div v-for="t in store.toasts" :key="t.id" class="toast">{{ t.msg }}</div>
    </div>
  </Teleport>
</template>

<style scoped>
.toast-container { position: fixed; right: 28px; bottom: 24px; z-index: 30; display: flex; flex-direction: column; gap: 8px; }
.toast {
  max-width: min(360px, calc(100vw - 40px)); padding: 10px 12px;
  border: 1px solid var(--border); border-radius: 6px;
  background: var(--panel-raised); color: var(--text); font-size: 12px;
  box-shadow: 0 16px 42px rgba(0,0,0,0.42);
}
</style>
