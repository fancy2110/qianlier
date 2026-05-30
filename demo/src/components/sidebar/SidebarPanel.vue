<script setup>
import SidebarHeader from './SidebarHeader.vue'
import SidebarSearch from './SidebarSearch.vue'
import SidebarFilters from './SidebarFilters.vue'
import SidebarViewToggle from './SidebarViewToggle.vue'
import RecordList from './RecordList.vue'
import RecordTree from './RecordTree.vue'
import { useTrafficStore } from '@/stores/traffic'

const store = useTrafficStore()
</script>
<template>
  <aside class="sidebar">
    <SidebarHeader />
    <SidebarSearch />
    <SidebarFilters />
    <SidebarViewToggle />
    <RecordTree v-if="store.view === 'tree'" />
    <RecordList v-else />
  </aside>
</template>

<style scoped>
.sidebar {
  min-width: 0; min-height: 0; display: grid;
  grid-template-rows: auto auto auto auto minmax(0, 1fr);
  background: var(--panel); border-right: 1px solid var(--border);
}
</style>
