<script setup>
defineProps({
    modelValue: Object
});

defineEmits(['update:modelValue']);
</script>

<template>
    <div class="space-y-6">
        <h3 class="text-xl font-bold mb-4">网关配置</h3>
        <div class="grid grid-cols-2 gap-6">
            <div>
                <label class="block mb-2">主机地址</label>
                <InputText :modelValue="modelValue?.host"
                    @update:modelValue="v => $emit('update:modelValue', { ...modelValue, host: v })"
                    placeholder="输入主机地址" class="w-full" />
            </div>
            <div>
                <label class="block mb-2">端口号</label>
                <InputNumber :modelValue="modelValue?.port"
                    @update:modelValue="v => $emit('update:modelValue', { ...modelValue, port: v })" :min="1"
                    :useGrouping="false" :max="65535" class="w-full" />
            </div>
        </div>
    </div>
</template>
