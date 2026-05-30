<script setup>
defineProps({ record: Object })
</script>
<template>
  <div class="split">
    <section class="card">
      <div class="card-title">Request Headers</div>
      <table class="tbl"><tbody>
        <tr v-for="(v,k) in record.requestHeaders" :key="k"><th>{{ k }}</th><td>{{ v }}</td></tr>
      </tbody></table>
    </section>
    <section class="card">
      <div class="card-title">Payload</div>
      <pre class="code"><code>{{ record.requestBody || '[empty]' }}</code></pre>
    </section>
  </div>
</template>

<style scoped>
.split { display: grid; grid-template-columns: repeat(2, 1fr); gap: 12px; }
.card { min-width: 0; border: 1px solid var(--border); border-radius: 6px; background: var(--panel); padding: 12px; }
.card-title { margin-bottom: 8px; color: var(--text-dim); text-transform: uppercase; font-size: 12px; font-weight: 850; letter-spacing: 0.08em; }
.tbl { width: 100%; border-collapse: collapse; }
.tbl th, .tbl td { padding: 6px 8px; border-bottom: 1px solid rgba(255,255,255,0.05); text-align: left; }
.tbl th { color: var(--text-muted); font-weight: 750; }
.tbl td { font-family: var(--mono); overflow-wrap: anywhere; font-size: 11px; }
.code { overflow: auto; max-height: 360px; margin: 0; padding: 12px; border: 1px solid var(--border-soft); border-radius: 6px; background: #171a20; color: #dbe4f0; font-family: var(--mono); font-size: 11px; line-height: 1.55; white-space: pre; }
</style>
