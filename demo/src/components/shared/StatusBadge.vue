<script setup>
defineProps({ code: Number })
const cls = (c) => `s${Math.floor(c / 100)}`
</script>
<template>
  <span class="status-badge" :class="cls(code)">{{ code }}</span>
</template>

<style scoped>
.status-badge { font-weight: 800; }
.s2 { color: var(--green); } .s3 { color: var(--cyan); }
.s4 { color: var(--amber); } .s5 { color: var(--red); }
</style>
