<script setup>
defineProps({
  modelValue: Object
});

defineEmits(['update:modelValue']);
</script>

<template>
  <div class="space-y-6">
    <h3 class="text-xl font-bold mb-4">连接设置</h3>
    <div class="grid grid-cols-2 gap-6">
      <div>
        <label class="block mb-2">最大连接数</label>
        <InputNumber 
          :modelValue="modelValue?.maxConnections"
          @update:modelValue="v => $emit('update:modelValue', { ...modelValue, maxConnections: v })"
          :min="1" :max="1000" 
          class="w-full" />
      </div>
      <div>
        <label class="block mb-2">超时时间（秒）</label>
        <InputNumber 
          :modelValue="modelValue?.timeout"
          @update:modelValue="v => $emit('update:modelValue', { ...modelValue, timeout: v })"
          :min="1" :max="300" 
          class="w-full" />
      </div>
    </div>
  </div>
</template>
