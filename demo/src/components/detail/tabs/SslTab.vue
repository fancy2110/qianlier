<script setup>
defineProps({ record: Object })
</script>
<template>
  <section class="card">
    <div class="card-title">SSL</div>
    <div class="kv"><span class="kv-key">Enabled</span><span class="kv-val">{{ record.tls ? 'Yes' : 'No' }}</span></div>
    <div class="kv"><span class="kv-key">Version</span><span class="kv-val">{{ record.tls ? 'TLS 1.3' : '—' }}</span></div>
    <div class="kv"><span class="kv-key">Protocol</span><span class="kv-val">{{ record.protocol }}</span></div>
    <div class="kv"><span class="kv-key">Remote Address</span><span class="kv-val">{{ record.remote }}</span></div>
  </section>
</template>

<style scoped>
.card { border: 1px solid var(--border); border-radius: 6px; background: var(--panel); padding: 12px; }
.card-title { margin-bottom: 8px; color: var(--text-dim); text-transform: uppercase; font-size: 12px; font-weight: 850; letter-spacing: 0.08em; }
.kv { display: grid; grid-template-columns: minmax(96px,138px) 1fr; gap: 10px; padding: 4px 0; border-bottom: 1px solid rgba(255,255,255,0.04); }
.kv:last-child { border-bottom: 0; }
.kv-key { color: var(--text-muted); }
.kv-val { color: var(--text); font-family: var(--mono); }
</style>
