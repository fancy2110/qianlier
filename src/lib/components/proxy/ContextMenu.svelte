<script lang="ts">
  import { trafficStore } from '$lib/stores/trafficStore';
  import { writeText } from '@tauri-apps/plugin-clipboard-manager';
  import type { TrafficRecord } from '$lib/types/traffic';

  let { record, x, y, onclose }: {
    record: TrafficRecord;
    x: number;
    y: number;
    onclose: () => void;
  } = $props();

  function buildUrl(rec: TrafficRecord): string {
    const scheme = rec.tlsEnabled ? 'https' : 'http';
    const host = rec.host || 'localhost';
    const path = rec.path || '/';
    return `${scheme}://${host}${path}`;
  }

  function buildCurl(rec: TrafficRecord): string {
    const url = buildUrl(rec);
    const method = rec.method || 'GET';
    return `curl -X ${method} '${url}'`;
  }

  async function copyUrl() {
    try {
      await writeText(buildUrl(record));
    } catch { /* ignore */ }
    onclose();
  }

  async function copyCurl() {
    try {
      await writeText(buildCurl(record));
    } catch { /* ignore */ }
    onclose();
  }

  function focusHost() {
    trafficStore.getState().setSearch(record.host);
    onclose();
  }

  async function exportHar() {
    try {
      const url = `${record.tlsEnabled ? 'https' : 'http'}://${record.host || ''}${record.path || '/'}`;
      const har = {
        log: {
          version: '1.2',
          creator: { name: 'Qianlier', version: '0.0.1' },
          entries: [{
            startedDateTime: new Date().toISOString(),
            request: { method: record.method || 'GET', url, bodySize: record.responseSize || 0 },
            response: { status: record.statusCode || 200, bodySize: record.responseSize || 0 },
            time: record.durationMs || 0,
          }]
        }
      };
      const blob = new Blob([JSON.stringify(har, null, 2)], { type: 'application/json' });
      const a = document.createElement('a');
      a.href = URL.createObjectURL(blob);
      a.download = `${record.host || 'record'}-${Date.now()}.har`;
      a.click();
      URL.revokeObjectURL(a.href);
    } catch (e) {
      console.warn('Failed to export HAR:', e);
    }
    onclose();
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      onclose();
    }
  }

  function handleBackdropClick(e: MouseEvent) {
    if (e.target === e.currentTarget) {
      onclose();
    }
  }

  // Adjust position to keep menu within viewport
  let adjustedX = $derived(Math.min(x, (typeof window !== 'undefined' ? window.innerWidth : 1920) - 200));
  let adjustedY = $derived(Math.min(y, (typeof window !== 'undefined' ? window.innerHeight : 1080) - 180));
</script>

<svelte:window onkeydown={handleKeydown} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="context-menu-backdrop" onclick={handleBackdropClick} onkeydown={undefined}>
  <div class="context-menu" style="left:{adjustedX}px; top:{adjustedY}px;" role="menu">
    <button class="context-item" role="menuitem" onclick={copyUrl}>
      <span class="context-icon">🔗</span>
      Copy URL
    </button>
    <button class="context-item" role="menuitem" onclick={copyCurl}>
      <span class="context-icon">📋</span>
      Copy cURL
    </button>
    <button class="context-item" role="menuitem" onclick={focusHost}>
      <span class="context-icon">🔍</span>
      Focus Host
    </button>
    <div class="context-divider"></div>
    <button class="context-item" role="menuitem" onclick={exportHar}>
      <span class="context-icon">📦</span>
      Export HAR
    </button>
  </div>
</div>

<style>
  .context-menu-backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
    border: none;
    background: transparent;
    cursor: default;
    padding: 0;
  }

  .context-menu {
    position: fixed;
    z-index: 51;
    min-width: 180px;
    padding: 4px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--panel-raised);
    box-shadow: 0 8px 32px rgba(0, 0, 0, 0.35);
  }

  .context-item {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text);
    font-size: 12px;
    text-align: left;
    cursor: pointer;
    white-space: nowrap;
  }

  .context-item:hover {
    background: var(--panel-soft);
  }

  .context-icon {
    width: 18px;
    text-align: center;
    font-size: 13px;
  }

  .context-divider {
    height: 1px;
    margin: 4px 6px;
    background: var(--border);
  }
</style>
