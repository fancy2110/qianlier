<script setup>
defineProps({ record: Object })
</script>
<template>
  <div class="split">
    <section class="card"><div class="card-title">Request</div><table class="tbl"><tbody>
      <tr v-for="(v,k) in record.requestHeaders" :key="'r'+k"><th>{{ k }}</th><td>{{ v }}</td></tr>
    </tbody></table></section>
    <section class="card"><div class="card-title">Response</div><table class="tbl"><tbody>
      <tr v-for="(v,k) in record.responseHeaders" :key="'s'+k"><th>{{ k }}</th><td>{{ v }}</td></tr>
    </tbody></table></section>
  </div>
</template>

<style scoped>
.split { display: grid; grid-template-columns: repeat(2, 1fr); gap: 12px; }
.card { border: 1px solid var(--border); border-radius: 6px; background: var(--panel); padding: 12px; }
.card-title { margin-bottom: 8px; color: var(--text-dim); text-transform: uppercase; font-size: 12px; font-weight: 850; letter-spacing: 0.08em; }
.tbl { width: 100%; border-collapse: collapse; }
.tbl th, .tbl td { padding: 6px 8px; border-bottom: 1px solid rgba(255,255,255,0.05); text-align: left; }
.tbl th { color: var(--text-muted); font-weight: 750; }
.tbl td { font-family: var(--mono); overflow-wrap: anywhere; font-size: 11px; }
</style>
