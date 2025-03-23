<script setup>
import { useLayout } from '@/layout/composables/layout';
import AppConfigurator from './AppConfigurator.vue';
import { ProxyService } from '@/service/ProxyService';
import { FilterMatchMode } from '@primevue/core/api';
import { useToast } from 'primevue/usetoast';
import { onMounted, ref } from 'vue';


const { toggleMenu, toggleDarkMode, isDarkTheme } = useLayout();

/**
 * ProxySettings config server info
 */
const settingsDialog = ref(false);
const server = ref({});
const submitted = ref(false);
const switchValue = ref(false);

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

function openConfigDialog() {
    server.value = {};
    submitted.value = false;
    settingsDialog.value = true;
}

function dismissConfigDialog() {
    settingsDialog.value = false;
    submitted.value = false;
}

function saveServerConfig() {
    submitted.value = true;

    if (server?.value.name?.trim()) {
        ProxyService.saveConfig(server.value);
        settingsDialog.value = false;
        server.value = {};
    }
}

function onConnectSwitchChanged(newValue) {
    console.log("server connect switch", newValue);
    ProxyService.connect(switchValue.value);
}

</script>

<template>
    <div class="layout-topbar">
        <div class="layout-topbar-logo-container">
            <button class="layout-menu-button layout-topbar-action" @click="toggleMenu">
                <i class="pi pi-bars"></i>
            </button>
        </div>

        <div class="layout-topbar-actions">

            <div class="layout-topbar-menu hidden lg:block">
                <div class="layout-topbar-menu-content">

                    <ToggleSwitch v-model="switchValue" @update:modelValue="onConnectSwitchChanged" />


                    <button type="button" class="layout-topbar-action" @click="openConfigDialog">
                        <i class="pi pi-cog"></i>
                        <span>Messages</span>
                    </button>
                    <button type="button" class="layout-topbar-action">
                        <i class="pi pi-user"></i>
                        <span>Profile</span>
                    </button>
                </div>
            </div>
        </div>
    </div>

    <Dialog v-model:visible="settingsDialog" :style="{ width: '450px' }" header="Server Settings" :modal="true">
        <div class="flex flex-col gap-6">
            <div>
                <label for="name" class="block font-bold mb-3">Name</label>
                <InputText id="name" v-model.trim="server.name" required="true" autofocus
                    :invalid="submitted && !server.name" fluid />
                <small v-if="submitted && !server.name" class="text-red-500">Name is required.</small>
            </div>
            <div>
                <label for="description" class="block font-bold mb-3">Description</label>
                <Textarea id="description" v-model="server.description" required="true" rows="3" cols="20" fluid />
            </div>
            <div>
                <label for="protocol" class="block font-bold mb-3">Protocol</label>
                <Select id="protocol" v-model="server.protocol" :options="protocols" optionLabel="label"
                    placeholder="Select a Protocol" fluid></Select>
            </div>

            <div class="grid grid-cols-12 gap-4">
                <div class="col-span-6 flex-col">
                    <div>
                        <label for="host" class="block font-bold mb-3">Host</label>
                        <InputText id="host" v-model="server.host" placeholder="127.0.0.1" :invalid="invalidIP"
                            @keydown="ipInputFilter" @blur="validateIP" autocomplete="off" autocorrect="off"
                            autocapitalize="off" />
                    </div>
                    <small v-if="invalidIP" class="text-red-500">请输入有效的IP地址</small>
                </div>
                <div class="col-span-6">
                    <label for="port" class="block font-bold mb-3">Port</label>
                    <InputNumber id="port" v-model="server.port" :min=0 :max=65535 integeronly fluid />
                </div>
            </div>
        </div>

        <template #footer>
            <Button label="Cancel" icon="pi pi-times" text @click="dismissConfigDialog" />
            <Button label="Save" icon="pi pi-check" @click="saveServerConfig" />
        </template>
    </Dialog>

</template>
