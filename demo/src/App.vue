<script setup>
import AppTitleBar from './components/layout/AppTitleBar.vue'
import AppToolbar from './components/layout/AppToolbar.vue'
import AppStatusBar from './components/layout/AppStatusBar.vue'
import SidebarPanel from './components/sidebar/SidebarPanel.vue'
import DetailPanel from './components/detail/DetailPanel.vue'
import ContextMenu from './components/overlays/ContextMenu.vue'
import SettingsModal from './components/overlays/SettingsModal.vue'
import AppToast from './components/overlays/AppToast.vue'
</script>

<template>
  <div class="shell">
    <section class="app-window">
      <AppTitleBar />
      <AppToolbar />
      <section class="workspace">
        <SidebarPanel />
        <DetailPanel />
      </section>
      <AppStatusBar />
    </section>
  </div>
  <ContextMenu />
  <SettingsModal />
  <AppToast />
</template>

<style>
/* Global CSS variables */
:root {
  color-scheme: dark;
  --window-bg: #17191d; --panel: #202329; --panel-raised: #262a31;
  --panel-soft: #2d323b; --border: #373c46;
  --border-soft: rgba(255,255,255,0.07); --text: #e5e7eb;
  --text-muted: #9ca3af; --text-dim: #6b7280;
  --blue: #4f8cff; --cyan: #22d3ee; --green: #35d07f;
  --amber: #f5b84b; --red: #f87171; --violet: #a78bfa;
  --radius: 6px;
  --mono: "SF Mono", Menlo, Consolas, monospace;
  --sans: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
}
* { box-sizing: border-box; margin: 0; }
body {
  margin: 0; background: #0d0f13; color: var(--text);
  font-family: var(--sans); font-size: 12px;
  -webkit-font-smoothing: antialiased;
}
button, input, textarea, select { font: inherit; color: inherit; }
.shell {
  width: min(1440px, 100vw); height: min(920px, 100vh);
  min-height: 720px; margin: 0 auto; padding: 18px; display: grid;
}
.app-window {
  min-width: 0; min-height: 0; display: grid;
  grid-template-rows: 38px 46px minmax(0, 1fr) 28px;
  overflow: hidden; background: var(--window-bg);
  border: 1px solid #2c313a; border-radius: 10px;
  box-shadow: 0 24px 80px rgba(0,0,0,0.48);
}
.workspace {
  min-height: 0; display: grid;
  grid-template-columns: minmax(232px, 292px) minmax(0, 1fr);
  overflow: hidden;
}
@media (max-width: 920px) {
  .shell { padding: 0; height: 100vh; min-height: 680px; }
  .app-window { border-radius: 0; border-left: 0; border-right: 0; }
  .workspace { grid-template-columns: minmax(210px, 36vw) 1fr; }
}
</style>
