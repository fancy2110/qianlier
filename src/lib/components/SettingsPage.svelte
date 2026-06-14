<script lang="ts">
  import { settingsStore } from '$lib/stores/settingsStore';
  import type { DaoSettings } from '$lib/types/settings';

  let { onclose }: { onclose: () => void } = $props();
  let activeSection = $state('proxy');
  let settings = $derived(settingsStore.getState().settings);

  const sections = ['proxy', 'security', 'storage', 'about'];

  function update(key: keyof DaoSettings, value: any) {
    settingsStore.getState().updateSettings({ [key]: value } as Partial<DaoSettings>);
  }
</script>

<div class="settings-backdrop open">
  <button class="settings-scrim" aria-label="Close settings" onclick={onclose}></button>
  <section class="settings-dialog">
    <header class="settings-title">
      <span>Settings</span>
      <button class="small-icon-button" onclick={onclose}>×</button>
    </header>

    <div class="settings-body">
      <nav class="settings-nav">
        {#each sections as s}
          <button
            class:active={activeSection === s}
            onclick={() => activeSection = s}
          >
            {s.charAt(0).toUpperCase() + s.slice(1)}
          </button>
        {/each}
      </nav>

      <div class="settings-panel">
        {#if activeSection === 'proxy'}
          <h3 class="settings-heading">Proxy Settings</h3>
          <div class="setting-row"><strong>HTTP Port</strong><input type="number" class="field" value={settings.http_port || ''} placeholder="8080" onchange={(e) => update('http_port', parseInt((e.target as HTMLInputElement).value) || undefined)} /></div>
          <div class="setting-row"><strong>HTTPS Port</strong><input type="number" class="field" value={settings.https_port || ''} placeholder="8443" onchange={(e) => update('https_port', parseInt((e.target as HTMLInputElement).value) || undefined)} /></div>
          <div class="setting-row"><strong>Max Clients</strong><input type="number" class="field" value={settings.max_clients} onchange={(e) => update('max_clients', parseInt((e.target as HTMLInputElement).value) || 512)} /></div>
          <label class="setting-row"><strong>Keepalive</strong><input type="checkbox" checked={settings.keepalive} onchange={(e) => update('keepalive', (e.target as HTMLInputElement).checked)} /></label>
          <label class="setting-row"><strong>Capture HTTP Body</strong><input type="checkbox" checked={settings.capture_body} onchange={(e) => update('capture_body', (e.target as HTMLInputElement).checked)} /></label>
          <label class="setting-row"><strong>Storage Enabled</strong><input type="checkbox" checked={settings.storage_enabled} onchange={(e) => update('storage_enabled', (e.target as HTMLInputElement).checked)} /></label>
        {:else if activeSection === 'security'}
          <h3 class="settings-heading">SSL / Security</h3>
          <label class="setting-row"><strong>SSL/TLS MITM</strong><input type="checkbox" checked={settings.ssl_proxying_enabled} onchange={(e) => update('ssl_proxying_enabled', (e.target as HTMLInputElement).checked)} /></label>
        {:else if activeSection === 'storage'}
          <h3 class="settings-heading">Storage & Persistence</h3>
          <label class="setting-row"><strong>Traffic storage</strong><input type="checkbox" checked={settings.storage_enabled} onchange={(e) => update('storage_enabled', (e.target as HTMLInputElement).checked)} /></label>
          <label class="setting-row"><strong>Full body persistence</strong><input type="checkbox" checked={settings.full_persistence} onchange={(e) => update('full_persistence', (e.target as HTMLInputElement).checked)} /></label>
        {:else if activeSection === 'about'}
          <h3 class="settings-heading">About</h3>
          <div class="setting-row"><strong>Application</strong><span>Qianlier — Traffic Inspector</span></div>
          <div class="setting-row"><strong>Version</strong><span>0.0.1</span></div>
          <div class="setting-row"><strong>Runtime</strong><span>Tauri 2.x + Svelte 5</span></div>
        {/if}
      </div>
    </div>
  </section>
</div>
