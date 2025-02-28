<script setup lang="ts">
import { ref } from 'vue';
// 修改为相对路径
import { ProxyService } from '@/service/ProxyService';

// 定义菜单和上下文菜单的引用
const menu = ref(null);
const contextMenu = ref(null);

// 使用 Channel 监听
ProxyService.setup()

// 切换菜单的函数
function toggleMenu(event) {
  menu.value.toggle(event);
}

// 处理右键上下文菜单的函数
function onConnectButtonClick() {
    console.log('Connect button clicked!');
}

</script>

<template>
    <div class="card">
        <div class="flex gap-2 mb-4">
            <div class="font-semibold text-xl">Proxy</div>
            <div class="flex gap-2">
                <Tag icon="pi pi-user" value="Primary"></Tag>
                <Tag icon="pi pi-check" severity="success" value="Success"></Tag>
                <Tag icon="pi pi-info-circle" severity="info" value="Info"></Tag>
                <Tag icon="pi pi-exclamation-triangle" severity="warn" value="Warn"></Tag>
                <Tag icon="pi pi-times" severity="danger" value="Danger"></Tag>
            </div>
        </div>

        <div class="flex gap-2">
            <div class="flex items-center col-span-12 mb-2 md:col-span-2 md:mb-0">
                <IconField>
                    <InputIcon class="pi pi-user" />
                    <InputText type="text" placeholder="Username" />
                </IconField>
            </div>

            <div class="flex items-center col-span-12 mb-2 md:col-span-2 md:mb-0">
                <IconField>
                    <InputIcon class="pi pi-user" />
                    <InputText type="text" placeholder="Username" />
                </IconField>
            </div>
            <Button label="Submit" @click="onConnectButtonClick"></Button>
        </div>
    </div>
</template>
