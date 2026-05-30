<script setup>
defineProps({ method: String })
</script>
<template>
  <span class="method-badge" :class="method?.toLowerCase()">
    {{ method === 'DELETE' ? 'DEL' : method }}
  </span>
</template>

<style scoped>
.method-badge {
  display: inline-grid; place-items: center;
  height: 20px; min-width: 38px; padding: 0 4px;
  border-radius: 4px; font-size: 10px; font-weight: 800;
}
.method-badge.get    { color: var(--cyan);   background: rgba(34,211,238,0.13); }
.method-badge.post   { color: var(--green);  background: rgba(53,208,127,0.13); }
.method-badge.put,
.method-badge.patch  { color: var(--amber);  background: rgba(245,184,75,0.14); }
.method-badge.delete { color: var(--red);    background: rgba(248,113,113,0.14); }
</style>
