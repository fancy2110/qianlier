<script setup>
import { useTrafficStore } from '@/stores/traffic'
import RecordItem from './RecordItem.vue'

const store = useTrafficStore()
</script>
<template>
  <div class="records">
    <template v-if="store.filteredRecords.length">
      <RecordItem v-for="r in store.filteredRecords" :key="r.id" :record="r" :compact="false" />
    </template>
    <div v-else class="empty">No matching records</div>
  </div>
</template>

<style scoped>
.records { min-height: 0; overflow: auto; }
.empty { height: 100%; display: grid; place-items: center; color: var(--text-dim); }
</style>
