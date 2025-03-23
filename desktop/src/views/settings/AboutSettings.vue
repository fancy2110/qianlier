<script setup>
defineProps({
    modelValue: Object
});
</script>

<template>
    <div class="prose max-w-none">
        <h3 class="text-xl font-bold mb-4">软件说明</h3>
        <div class="space-y-4">
            <div class="flex items-center gap-4">
                <!-- <img src="/logo.svg" class="w-16 h-16" alt="App Logo"> -->
                <div>
                    <h4 class="font-bold text-lg">Qianlier Desktop</h4>
                    <p class="text-gray-500">版本号：1.2.0</p>
                </div>
            </div>
            <div class="space-y-2">
                <p>© 2024 Qianlier Tech. 保留所有权利</p>
                <p class="text-sm text-gray-500">基于 PrimeVue 3.8.0 构建</p>
                <p class="text-sm text-gray-500">遵循 MIT 开源协议</p>
            </div>
        </div>
    </div>
</template>
