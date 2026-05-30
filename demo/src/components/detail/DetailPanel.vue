<script setup>
import RequestHeader from './RequestHeader.vue'
import TabBar from './TabBar.vue'
import TabContent from './TabContent.vue'
</script>
<template>
  <section class="detail">
    <RequestHeader />
    <TabBar />
    <TabContent />
  </section>
</template>

<style scoped>
.detail {
  min-width: 0; min-height: 0; display: grid;
  grid-template-rows: auto auto minmax(0, 1fr);
  background: var(--window-bg);
}
</style>
