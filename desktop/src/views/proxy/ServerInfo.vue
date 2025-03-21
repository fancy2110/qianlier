<script setup lang="ts">
import { ref, onMounted } from 'vue';
import { ProxyService } from '../../service/ProxyService';

// 定义变量，将 port 的初始值改为字符串类型
const ipAddress = ref('');
const port = ref('8080');

ProxyService.setup();

// 在组件挂载时获取初始化数据
onMounted(() => {
    const { ipAddress: initialIp, port: initialPort } = ProxyService.getInitialData();
    ipAddress.value = initialIp;
    port.value = initialPort.toString(); // 将端口号转换为字符串
});

// 定义点击事件处理函数
const onConnectButtonClick = () => {
    const parsedPort = parseInt(port.value, 10);
    if (ipAddress.value &&!isNaN(parsedPort) && parsedPort > 0 && parsedPort <= 65535) {
        ProxyService.connect(ipAddress.value, parsedPort);
    } else {
        console.error('IP 地址和端口不能为空，且端口号必须在 1 到 65535 之间');
    }
};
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
                    <InputText type="text" placeholder="IP地址" v-model="ipAddress" />
                </IconField>
            </div>
            <div class="flex items-center col-span-12 mb-2 md:col-span-2 md:mb-0">
                <IconField>
                    <InputIcon class="pi pi-user" />
                    <!-- 保持输入类型为 number -->
                    <InputText type="number" placeholder="端口" v-model="port" />
                </IconField>
            </div>
            <Button label="Submit" @click="onConnectButtonClick"></Button>
        </div>
    </div>
</template>
