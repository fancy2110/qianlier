<script setup>
defineProps({
  modelValue: Object
});

defineEmits(['update:modelValue']);
</script>

<template>
  <div class="space-y-6">
    <h3 class="text-xl font-bold mb-4">HTTPS证书配置</h3>
    <div class="space-y-4">
      <div>
        <label class="block mb-2">证书文件</label>
        <FileUpload mode="basic" 
                  chooseLabel="选择证书文件" 
                  accept=".pem,.crt"
                  @select="(e) => $emit('update:modelValue', { ...modelValue, certFile: e.files[0] })" />
      </div>
      <div>
        <label class="block mb-2">私钥</label>
        <InputText :modelValue="modelValue?.privateKey" 
                 @update:modelValue="v => $emit('update:modelValue', { ...modelValue, privateKey: v })"
                 type="password"
                 placeholder="输入私钥内容" />
      </div>
    </div>
  </div>
</template>
