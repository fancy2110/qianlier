<script setup>
const props = defineProps({ timing: Object })
const entries = [
  ['DNS Lookup','dns'],['TCP Connect','tcp'],['TLS Handshake','tls'],
  ['Request Sent','request'],['TTFB','ttfb'],['Download','download']
]
const max = Math.max(...entries.map(([,k]) => props.timing[k] || 0), 1)
</script>
<template>
  <div v-for="[label, key] in entries" :key="key" class="timing-row">
    <span class="timing-label">{{ label }}</span>
    <span class="bar-shell">
      <span class="bar" :class="key" :style="{ width: Math.max(2, ((timing[key]||0) / max) * 100) + '%' }"></span>
    </span>
    <span class="duration">{{ timing[key] || 0 }}ms</span>
  </div>
</template>

<style scoped>
.timing-row { display: grid; grid-template-columns: 100px 1fr 48px; align-items: center; gap: 8px; margin: 6px 0; }
.timing-label { color: var(--text-muted); font-size: 11px; }
.bar-shell { height: 14px; overflow: hidden; border-radius: 3px; background: var(--panel-soft); }
.bar { height: 100%; min-width: 2px; border-radius: 3px; }
.bar.dns { background: var(--violet); } .bar.tcp { background: var(--cyan); }
.bar.tls { background: var(--blue); } .bar.request { background: var(--amber); }
.bar.ttfb { background: var(--green); } .bar.download { background: #84cc16; }
.duration { color: var(--text-dim); font-family: var(--mono); font-size: 10px; }
</style>
