<script setup>
import { useTheme } from '@/composables/useTheme'
import { useTrafficStore } from '@/stores/traffic'

const { dark, toggle } = useTheme()
const store = useTrafficStore()
</script>
<template>
  <header class="titlebar">
    <div class="window-dots">
      <span class="dot red"></span><span class="dot yellow"></span><span class="dot green"></span>
    </div>
    <div class="title">Qianlier Network Inspector</div>
    <div class="title-actions">
      <button class="icon-btn" title="Toggle theme" @click="toggle">{{ dark ? '◐' : '◑' }}</button>
      <button class="icon-btn" title="Settings" @click="store.settingsOpen = true">⚙</button>
    </div>
  </header>
</template>

<style scoped>
.titlebar {
  display: grid; grid-template-columns: 110px 1fr 110px;
  align-items: center; padding: 0 12px; height: 38px;
  background: var(--panel); border-bottom: 1px solid var(--border);
}
.window-dots { display: flex; gap: 7px; }
.dot { width: 11px; height: 11px; border-radius: 50%; }
.dot.red { background: #ff5f57; } .dot.yellow { background: #febc2e; } .dot.green { background: #28c840; }
.title { justify-self: center; color: var(--text-muted); font-weight: 650; }
.title-actions { justify-self: end; display: flex; gap: 6px; }
.icon-btn {
  width: 28px; height: 26px; display: inline-grid; place-items: center;
  border: 1px solid transparent; background: transparent; border-radius: 6px;
  cursor: pointer; color: var(--text-muted); font-size: 15px;
}
.icon-btn:hover { background: var(--panel-soft); border-color: var(--border-soft); }
</style>
