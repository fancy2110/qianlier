<script setup>
import { ref, watch } from 'vue'
import { useTrafficStore } from '@/stores/traffic'
import { useTheme } from '@/composables/useTheme'

const store = useTrafficStore()
const { dark, toggle } = useTheme()

const pages = ['General', 'Proxy', 'Update', 'About']
const themeSelect = ref(dark.value ? 'Dark' : 'Light')

watch(themeSelect, v => { if ((v === 'Dark') !== dark.value) toggle() })
</script>
<template>
  <Teleport to="body">
    <div v-if="store.settingsOpen" class="backdrop" @click.self="store.settingsOpen = false">
      <section class="dialog">
        <header class="dialog-title">
          <span>⚙ Settings</span>
          <button class="close-btn" @click="store.settingsOpen = false">✕</button>
        </header>
        <div class="body">
          <nav class="nav">
            <button v-for="p in pages" :key="p"
              :class="{ active: store.settingsPage === p }"
              @click="store.settingsPage = p">{{ p }}</button>
          </nav>
          <div class="panel">
            <template v-if="store.settingsPage === 'General'">
              <div class="row"><strong>Theme</strong>
                <select class="field" v-model="themeSelect"><option>Dark</option><option>Light</option></select>
              </div>
              <div class="row"><strong>Persist sessions</strong><span class="switch on"></span></div>
              <div class="row"><strong>Max records</strong><input class="field" value="5000" /></div>
            </template>
            <template v-else-if="store.settingsPage === 'Proxy'">
              <div class="row"><strong>HTTP port</strong><input class="field" value="8080" /></div>
              <div class="row"><strong>HTTPS intercept</strong><span class="switch on"></span></div>
              <div class="row"><strong>Listen address</strong><input class="field" value="0.0.0.0" /></div>
            </template>
            <template v-else-if="store.settingsPage === 'Update'">
              <div class="row"><strong>Release channel</strong>
                <select class="field"><option>Stable</option><option>Nightly</option></select>
              </div>
              <div class="row"><strong>Auto check</strong><span class="switch on"></span></div>
            </template>
            <template v-else>
              <div class="row"><strong>Application</strong><span>Qianlier</span></div>
              <div class="row"><strong>Version</strong><span>Prototype</span></div>
              <div class="row"><strong>Runtime</strong><span>GPUI desktop shell</span></div>
            </template>
          </div>
        </div>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.backdrop { position: fixed; inset: 0; z-index: 25; display: grid; place-items: center; background: rgba(0,0,0,0.42); }
.dialog {
  width: min(760px, calc(100vw - 32px)); max-height: min(620px, calc(100vh - 32px));
  display: grid; grid-template-rows: 42px 1fr; overflow: hidden;
  border: 1px solid var(--border); border-radius: 8px; background: var(--panel);
  box-shadow: 0 30px 90px rgba(0,0,0,0.58);
}
.dialog-title { display: flex; align-items: center; justify-content: space-between; padding: 0 12px; border-bottom: 1px solid var(--border); font-weight: 750; }
.close-btn { width: 24px; height: 22px; padding: 0; border: 1px solid transparent; background: transparent; border-radius: 6px; cursor: pointer; color: var(--text-muted); font-size: 13px; }
.close-btn:hover { background: var(--panel-soft); border-color: var(--border-soft); }
.body { min-height: 0; display: grid; grid-template-columns: 170px 1fr; }
.nav { padding: 10px; border-right: 1px solid var(--border); }
.nav button { width: 100%; height: 32px; margin-bottom: 4px; border: 0; border-radius: 6px; background: transparent; color: var(--text-muted); text-align: left; cursor: pointer; padding: 0 10px; font-size: 12px; }
.nav button.active { background: rgba(79,140,255,0.16); color: var(--text); }
.panel { overflow: auto; padding: 14px; }
.row { display: grid; grid-template-columns: minmax(130px,180px) 1fr; gap: 12px; align-items: center; padding: 10px 0; border-bottom: 1px solid rgba(255,255,255,0.05); }
.field { height: 30px; border: 1px solid var(--border); border-radius: 6px; background: #171a20; color: var(--text); padding: 0 8px; outline: 0; font-size: 12px; }
.switch { width: 42px; height: 24px; display: inline-flex; align-items: center; padding: 2px; border: 0; border-radius: 999px; background: var(--panel-soft); cursor: pointer; }
.switch::after { content: ''; width: 20px; height: 20px; border-radius: 50%; background: var(--text-muted); transition: transform 0.15s, background 0.15s; }
.switch.on { background: rgba(53,208,127,0.22); }
.switch.on::after { transform: translateX(18px); background: var(--green); }
</style>
