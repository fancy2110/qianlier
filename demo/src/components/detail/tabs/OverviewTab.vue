<script setup>
import TimingBars from '@/components/shared/TimingBars.vue'

defineProps({ record: Object })

function kv(label, val) { return { label, val } }
</script>
<template>
  <div class="overview-grid">
    <section class="card">
      <div class="card-title">General</div>
      <div class="kv" v-for="k in [
        kv('Request URL', record.url), kv('Request Method', record.method),
        kv('Status Code', `${record.status} ${record.statusText}`),
        kv('Remote Address', record.remote),
        kv('Protocol', `${record.protocol}${record.tls ? ' (TLS)' : ''}`)
      ]" :key="k.label">
        <span class="kv-key">{{ k.label }}</span><span class="kv-val">{{ k.val }}</span>
      </div>
    </section>
    <section class="card">
      <div class="card-title">Timing Breakdown</div>
      <TimingBars :timing="record.timing" />
    </section>
    <section class="card">
      <div class="card-title">Request Headers</div>
      <table class="tbl"><tbody>
        <tr v-for="(v,k) in record.requestHeaders" :key="k"><th>{{ k }}</th><td>{{ v }}</td></tr>
      </tbody></table>
    </section>
    <section class="card">
      <div class="card-title">Response Headers</div>
      <table class="tbl"><tbody>
        <tr v-for="(v,k) in record.responseHeaders" :key="k"><th>{{ k }}</th><td>{{ v }}</td></tr>
      </tbody></table>
    </section>
    <section class="card full">
      <div class="card-title">Request Body</div>
      <pre class="code"><code>{{ record.requestBody || '[empty]' }}</code></pre>
    </section>
    <section class="card full">
      <div class="card-title">Response Body</div>
      <pre class="code"><code>{{ record.responseBody || '[empty]' }}</code></pre>
    </section>
  </div>
</template>

<style scoped>
.overview-grid { display: grid; grid-template-columns: repeat(2, 1fr); gap: 12px; }
.card { min-width: 0; border: 1px solid var(--border); border-radius: 6px; background: var(--panel); padding: 12px; }
.card.full { grid-column: 1/-1; }
.card-title { margin-bottom: 8px; color: var(--text-dim); text-transform: uppercase; font-size: 12px; font-weight: 850; letter-spacing: 0.08em; }
.kv { display: grid; grid-template-columns: minmax(96px,138px) 1fr; gap: 10px; padding: 4px 0; border-bottom: 1px solid rgba(255,255,255,0.04); }
.kv:last-child { border-bottom: 0; }
.kv-key { color: var(--text-muted); }
.kv-val { color: var(--text); font-family: var(--mono); overflow-wrap: anywhere; }
.tbl { width: 100%; border-collapse: collapse; }
.tbl th, .tbl td { padding: 6px 8px; border-bottom: 1px solid rgba(255,255,255,0.05); text-align: left; }
.tbl th { color: var(--text-muted); font-weight: 750; }
.tbl td { font-family: var(--mono); overflow-wrap: anywhere; font-size: 11px; }
.code { overflow: auto; max-height: 360px; margin: 0; padding: 12px; border: 1px solid var(--border-soft); border-radius: 6px; background: #171a20; color: #dbe4f0; font-family: var(--mono); font-size: 11px; line-height: 1.55; white-space: pre; }
</style>
