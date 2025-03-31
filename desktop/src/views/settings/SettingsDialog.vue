<script setup>
import { ref } from 'vue';
import CertificateSettings from './CertificateSettings.vue';
import ConnectionsSettings from './ConnectionsSettings.vue';
import GatewaySettings from './GatewaySettings.vue';
import PrivacySettings from './PrivacySettings.vue';
import AboutSettings from './AboutSettings.vue';
import { ProxyService } from '@/service/ProxyService';

const props = defineProps({
    visible: Boolean
});

const emit = defineEmits(['update:visible']);

const currentSetting = ref('certificate');


const onSettingsItemClick = (e) => {
    console.log(e.item.value);
    currentSetting.value = e.item.value
};

const menuitems = ref([
    {
        label: 'System',
        items: [
            {
                label: 'HTTPS证书',
                command: onSettingsItemClick,
                value: 'certificate',
                icon: 'pi pi-fw pi-plus'
            },
            {
                label: 'Connections',
                value: 'connections',
                command: onSettingsItemClick,
                icon: 'pi pi-fw pi-user-edit'
            },
            {
                label: 'GateWay',
                command: onSettingsItemClick,
                value: 'gateway',
                icon: 'pi pi-fw pi-user-edit'
            }
        ]
    },
    {
        label: 'Users',
        items: [
            {
                label: '隐私协议',
                command: onSettingsItemClick,
                value: 'privacy',
                icon: 'pi pi-fw pi-list'
            },
            {
                label: '软件说明',
                command: onSettingsItemClick,
                value: 'about',
                icon: 'pi pi-fw pi-search'
            }
        ]
    }
]);

const settingsData = ref({
    certificate: { certFile: null, privateKey: '' },
    connections: { maxConnections: 100, timeout: 30 },
    gateway: { port: 8080 }
});

/**
 * ProxySettings config server info
 */
const server = ref({});
const submitted = ref(false);

/**
 * The net protocol which the server can support
 */
const protocols = ref([
    { label: 'Http/Https', value: 'http' },
    { label: 'TCP/UDP', value: 'socket' },
    { label: 'QUIC', value: 'quic' }
]);

// 在setup部分添加验证逻辑
const invalidIP = ref(false);

const ipInputFilter = (e) => {
    console.log(e.key);
    if (e.key === 'Backspace' || e.key === 'Delete' || e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
        return;
    }

    // 只允许数字和点号
    if (/[0-9.]/.test(e.key)) {
        let ip = e.target.value.split('.');
        if (ip.length >= 4 && e.key == '.') {
            e.preventDefault();
            return;
        }
    } else {
        e.preventDefault();
    }
};

const validateIP = () => {
    const ipPattern = /^(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)\.(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)\.(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)\.(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)$/;
    invalidIP.value = !ipPattern.test(server.value.host);
};

const saveServerConfig = () => {
    submitted.value = true;
    // console.log(settingsData.value);
    ProxyService.saveConfig(settingsData.value).then(res => {
        console.log(res);
    })
}
</script>

<template>
    <Dialog class="settings-dialog" :visible="props.visible" @update:visible="v => emit('update:visible', v)"
        header="系统设置" :modal=true :breakpoints="{ '1199px': '75vw', '575px': '90vw' }">
        <div class="settings-content flex gap-5">
            <!-- 左侧菜单 -->
            <Menu :model="menuitems" :exact="true" @item-click="onSettingsItemClick" />

            <!-- 右侧内容保持不变 -->
            <div class="flex-1 overflow-auto p-4">
                <component :is="{
                    certificate: CertificateSettings,
                    connections: ConnectionsSettings,
                    gateway: GatewaySettings,
                    privacy: PrivacySettings,
                    about: AboutSettings
                }[currentSetting]" v-model="settingsData[currentSetting]" />
            </div>
        </div>

        <template #footer>
            <Button label="保存" severity="primary" @click="saveServerConfig" />
        </template>
    </Dialog>
</template>
<style>
.p-dialog-content {
    padding: 0 !important;
}

.settings-dialog {
    width: 50vw;
}

.settings-content {
    min-width: 600px;
    min-height: 600px;

    .p-menu {
        width: 150px;
        border: none !important;
        border-radius: 0px;
        border-right: 1px solid var(--surface-border) !important;
    }
}
</style>
