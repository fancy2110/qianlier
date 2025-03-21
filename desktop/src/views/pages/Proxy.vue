<script setup>
import { ProductService } from '@/service/ProductService';
import { ProxyService } from '@/service/ProxyService';
import { FilterMatchMode } from '@primevue/core/api';
import { useToast } from 'primevue/usetoast';
import { onMounted, ref } from 'vue';

onMounted(() => {
    ProductService.getProducts().then((data) => (products.value = data));
});

/**
 * ProxySettings config server info
 */
const settingsDialog = ref(false);
const server = ref({});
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
    // 只允许数字和点号
    if (!/[0-9.]/.test(e.key) || e.target.value.split('.').length >= 4) {
        e.preventDefault();
    }
};

const validateIP = () => {
    const ipPattern = /^(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)\.(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)\.(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)\.(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)$/;
    invalidIP.value = !ipPattern.test(server.value.host);
};

const toast = useToast();
const dt = ref();
const products = ref();
const deleteProductDialog = ref(false);
const deleteProductsDialog = ref(false);
const selectedProducts = ref();
const filters = ref({
    global: { value: null, matchMode: FilterMatchMode.CONTAINS }
});
const submitted = ref(false);


function formatCurrency(value) {
    if (value) return value.toLocaleString('en-US', { style: 'currency', currency: 'USD' });
    return;
}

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
        console.log(server.value);

        settingsDialog.value = false;
        server.value = {};
    }
}

function editProduct(prod) {
    server.value = { ...prod };
    settingsDialog.value = true;
}

function confirmDeleteProduct(prod) {
    server.value = prod;
    deleteProductDialog.value = true;
}

function deleteProduct() {
    products.value = products.value.filter((val) => val.id !== server.value.id);
    deleteProductDialog.value = false;
    server.value = {};
    toast.add({ severity: 'success', summary: 'Successful', detail: 'Product Deleted', life: 3000 });
}

function findIndexById(id) {
    let index = -1;
    for (let i = 0; i < products.value.length; i++) {
        if (products.value[i].id === id) {
            index = i;
            break;
        }
    }

    return index;
}

function createId() {
    let id = '';
    var chars = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789';
    for (var i = 0; i < 5; i++) {
        id += chars.charAt(Math.floor(Math.random() * chars.length));
    }
    return id;
}

function exportCSV() {
    dt.value.exportCSV();
}

function confirmDeleteSelected() {
    deleteProductsDialog.value = true;
}

function deleteSelectedProducts() {
    products.value = products.value.filter((val) => !selectedProducts.value.includes(val));
    deleteProductsDialog.value = false;
    selectedProducts.value = null;
    toast.add({ severity: 'success', summary: 'Successful', detail: 'Products Deleted', life: 3000 });
}

function getStatusLabel(status) {
    switch (status) {
        case 'INSTOCK':
            return 'success';

        case 'LOWSTOCK':
            return 'warn';

        case 'OUTOFSTOCK':
            return 'danger';

        default:
            return null;
    }
}
</script>

<template>
    <div class="parent-full">
        <div class="parent-full">
            <Toolbar class="action-panel">
                <template #start>
                    <Button label="New" icon="pi pi-plus" severity="secondary" class="mr-2" @click="openConfigDialog" />
                    <Button label="Delete" icon="pi pi-trash" severity="secondary" @click="confirmDeleteSelected"
                        :disabled="!selectedProducts || !selectedProducts.length" />
                </template>

                <template #end>
                    <Button label="Export" icon="pi pi-upload" severity="secondary" @click="exportCSV($event)" />
                </template>
            </Toolbar>

            <Splitter class="mb-0 content-panel" layout="vertical">
                <SplitterPanel :size=50 :minSize=10>
                    <div class="h-full flex flex-col"> <!-- 新增外层容器 -->
                        <DataTable class="data-list" ref="dt" v-model:selection="selectedProducts" :value="products"
                            dataKey="id" :paginator="false" :rows=10 :filters="filters"
                            currentPageReportTemplate="Showing {first} to {last} of {totalRecords} products"
                            :virtual-scroller-options="{ itemSize: 30 }">

                            <Column selectionMode="multiple" style="width: 3rem" :exportable="false"></Column>
                            <Column field="code" header="Code" sortable style="min-width: 12rem"></Column>
                            <Column field="name" header="Name" sortable style="min-width: 16rem"></Column>
                            <Column header="Image">
                                <template #body="slotProps">
                                    <img :src="`https://primefaces.org/cdn/primevue/images/product/${slotProps.data.image}`"
                                        :alt="slotProps.data.image" class="rounded" style="width: 64px" />
                                </template>
                            </Column>
                            <Column field="price" header="Price" sortable style="min-width: 8rem">
                                <template #body="slotProps">
                                    {{ formatCurrency(slotProps.data.price) }}
                                </template>
                            </Column>
                            <Column field="category" header="Category" sortable style="min-width: 10rem"></Column>
                            <Column field="rating" header="Reviews" sortable style="min-width: 12rem">
                                <template #body="slotProps">
                                    <Rating :modelValue="slotProps.data.rating" :readonly="true" />
                                </template>
                            </Column>
                            <Column field="inventoryStatus" header="Status" sortable style="min-width: 12rem">
                                <template #body="slotProps">
                                    <Tag :value="slotProps.data.inventoryStatus"
                                        :severity="getStatusLabel(slotProps.data.inventoryStatus)" />
                                </template>
                            </Column>
                            <Column :exportable="false" style="min-width: 12rem">
                                <template #body="slotProps">
                                    <Button icon="pi pi-pencil" outlined rounded class="mr-2"
                                        @click="editProduct(slotProps.data)" />
                                    <Button icon="pi pi-trash" outlined rounded severity="danger"
                                        @click="confirmDeleteProduct(slotProps.data)" />
                                </template>
                            </Column>
                        </DataTable>
                    </div>
                </SplitterPanel>
                <SplitterPanel :size=50 :min-size=10>
                    <Splitter>
                        <SplitterPanel :size=50 :min-size=20>
                            <div className="flex items-center justify-center">Panel 2</div>
                        </SplitterPanel>
                        <SplitterPanel :size=50 :min-size=20>
                            <div className="flex items-center justify-center">Panel 3</div>
                        </SplitterPanel>
                    </Splitter>
                </SplitterPanel>
            </Splitter>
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
                        <InputNumber id="port" v-model="server.port" integeronly fluid />
                    </div>
                </div>
            </div>

            <template #footer>
                <Button label="Cancel" icon="pi pi-times" text @click="dismissConfigDialog" />
                <Button label="Save" icon="pi pi-check" @click="saveServerConfig" />
            </template>
        </Dialog>

        <Dialog v-model:visible="deleteProductDialog" :style="{ width: '450px' }" header="Confirm" :modal="true">
            <div class="flex items-center gap-4">
                <i class="pi pi-exclamation-triangle !text-3xl" />
                <span v-if="server">Are you sure you want to delete <b>{{ server.name }}</b>?</span>
            </div>
            <template #footer>
                <Button label="No" icon="pi pi-times" text @click="deleteProductDialog = false" />
                <Button label="Yes" icon="pi pi-check" @click="deleteProduct" />
            </template>
        </Dialog>

        <Dialog v-model:visible="deleteProductsDialog" :style="{ width: '450px' }" header="Confirm" :modal="true">
            <div class="flex items-center gap-4">
                <i class="pi pi-exclamation-triangle !text-3xl" />
                <span v-if="server">Are you sure you want to delete the selected products?</span>
            </div>
            <template #footer>
                <Button label="No" icon="pi pi-times" text @click="deleteProductsDialog = false" />
                <Button label="Yes" icon="pi pi-check" text @click="deleteSelectedProducts" />
            </template>
        </Dialog>
    </div>
</template>

<style scoped>
/* 可以根据需要添加额外的样式 */
.action-panel {
    padding: 0;
}

.parent-full {
    display: flex;
    flex-direction: column;
    flex: 1;
    height: 100vh;
    /* 新增根容器高度 */
    overflow: hidden;
}

.content-panel {
    overflow: hidden;
}

.data-list {
    height: 100%;
    /* 修改为固定高度 */
    flex: 1;
    /* 添加弹性布局 */
    overflow: auto;
    position: static;
    /* 移除绝对定位 */
}
</style>
