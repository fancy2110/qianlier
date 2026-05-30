<script setup>
defineProps({ record: Object })
</script>
<template>
  <section class="card">
    <div class="card-title">Notes</div>
    <textarea class="note" :value="record.notes" @input="record.notes = $event.target.value"></textarea>
  </section>
</template>

<style scoped>
.card { border: 1px solid var(--border); border-radius: 6px; background: var(--panel); padding: 12px; }
.card-title { margin-bottom: 8px; color: var(--text-dim); text-transform: uppercase; font-size: 12px; font-weight: 850; letter-spacing: 0.08em; }
.note { width: 100%; min-height: 180px; resize: vertical; border: 1px solid var(--border); border-radius: 6px; background: #171a20; color: var(--text); padding: 10px; outline: 0; font: inherit; }
</style>
