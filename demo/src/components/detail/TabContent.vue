<script setup>
import { useTrafficStore } from '@/stores/traffic'
import { shallowRef, watch } from 'vue'
import OverviewTab from './tabs/OverviewTab.vue'
import RequestTab from './tabs/RequestTab.vue'
import ResponseTab from './tabs/ResponseTab.vue'
import HeadersTab from './tabs/HeadersTab.vue'
import CookiesTab from './tabs/CookiesTab.vue'
import SslTab from './tabs/SslTab.vue'
import TimingTab from './tabs/TimingTab.vue'
import NotesTab from './tabs/NotesTab.vue'

const store = useTrafficStore()

const tabComponents = {
  Overview: OverviewTab, Request: RequestTab, Response: ResponseTab,
  Headers: HeadersTab, Cookies: CookiesTab, SSL: SslTab,
  Timing: TimingTab, Notes: NotesTab
}
</script>
<template>
  <div class="tab-content">
    <div v-if="!store.selectedRecord" class="empty">Select a record to view details</div>
    <component v-else :is="tabComponents[store.activeTab]" :record="store.selectedRecord" />
  </div>
</template>

<style scoped>
.tab-content { min-height: 0; overflow: auto; padding: 14px; }
.empty { height: 100%; display: grid; place-items: center; color: var(--text-dim); }
</style>
