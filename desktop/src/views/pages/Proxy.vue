<script setup>
import { ProductService } from '@/service/ProductService';
import { ProxyService } from '@/service/ProxyService';
import { FilterMatchMode } from '@primevue/core/api';
import { useToast } from 'primevue/usetoast';
import { onMounted, ref } from 'vue';

onMounted(() => {
    ProductService.getProducts().then((data) => (products.value = data));
});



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
                    <Button label="New" icon="pi pi-plus" severity="secondary" class="mr-2" />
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
