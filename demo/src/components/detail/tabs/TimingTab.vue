<script setup>
import TimingBars from '@/components/shared/TimingBars.vue'
defineProps({ record: Object })
</script>
<template>
  <section class="card">
    <div class="card-title">Timing</div>
    <TimingBars :timing="record.timing" />
  </section>
</template>

<style scoped>
.card { border: 1px solid var(--border); border-radius: 6px; background: var(--panel); padding: 12px; }
.card-title { margin-bottom: 8px; color: var(--text-dim); text-transform: uppercase; font-size: 12px; font-weight: 850; letter-spacing: 0.08em; }
</style>
