<script setup>
defineProps({ record: Object })
</script>
<template>
  <section class="card">
    <div class="card-title">Cookies</div>
    <table class="tbl">
      <thead><tr><th>Name</th><th>Value</th><th>Flags</th></tr></thead>
      <tbody>
        <tr v-if="!record.cookies.length"><td colspan="3">—</td></tr>
        <tr v-for="c in record.cookies" :key="c.name">
          <td>{{ c.name }}</td><td>{{ c.value }}</td><td>{{ c.flags }}</td>
        </tr>
      </tbody>
    </table>
  </section>
</template>

<style scoped>
.card { border: 1px solid var(--border); border-radius: 6px; background: var(--panel); padding: 12px; }
.card-title { margin-bottom: 8px; color: var(--text-dim); text-transform: uppercase; font-size: 12px; font-weight: 850; letter-spacing: 0.08em; }
.tbl { width: 100%; border-collapse: collapse; }
.tbl th, .tbl td { padding: 6px 8px; border-bottom: 1px solid rgba(255,255,255,0.05); text-align: left; }
.tbl th { color: var(--text-muted); font-weight: 750; }
.tbl td { font-family: var(--mono); overflow-wrap: anywhere; font-size: 11px; }
</style>
