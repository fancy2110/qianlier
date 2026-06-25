<script lang="ts">
  import { serviceStore } from '$lib/stores/serviceStore';
  import { trafficStore } from '$lib/stores/trafficStore';
  import type { NetworkMode } from '$lib/types/traffic';

  import { onMount } from 'svelte';

  const modes: { key: NetworkMode; label: string; endpoint: string }[] = [
    { key: 'proxy', label: 'Proxy', endpoint: '127.0.0.1:8080' },
    { key: 'pcap', label: 'PCAP', endpoint: 'en0 · live capture' },
    { key: 'vpn', label: 'VPN', endpoint: 'utun6 · system tunnel' },
  ];

  let currentMode = $state<NetworkMode>(serviceStore.getState().currentMode);
  let isRunning = $state(serviceStore.getState().isRunning);
  let endpoint = $derived(modes.find((mode) => mode.key === currentMode)?.endpoint || '');

  onMount(() => serviceStore.subscribe((state) => {
    currentMode = state.currentMode;
    isRunning = state.isRunning;
  }));

  function selectMode(mode: NetworkMode) {
    serviceStore.getState().setMode(mode);
    trafficStore.getState().loadRecords();
  }

  function toggleRunning() {
    if (isRunning) {
      serviceStore.getState().stop();
    } else if (currentMode === 'pcap') {
      // PCAP capture starts from the PCAP panel with device selection
      return;
    } else {
      serviceStore.getState().start();
    }
  }
</script>

<div class="toolbar">
  <div class="segmented" aria-label="Capture mode">
    {#each modes as m}
      <button
        class="segment"
        class:active={currentMode === m.key}
        onclick={() => selectMode(m.key)}
      >
        {m.label}
      </button>
    {/each}
  </div>

  <div class="status-pill">
    <span class="live-dot" class:idle={!isRunning}></span>
    <span>{endpoint}</span>
  </div>
  <div class="toolbar-spacer"></div>
  <div class="toolbar-actions">
    <button
      class="btn"
      class:primary={!isRunning}
      class:disabled={currentMode === 'pcap' && !isRunning}
      onclick={toggleRunning}
      title={currentMode === 'pcap' && !isRunning ? 'Select device in PCAP panel first' : ''}
    >
      {isRunning ? '● Running' : currentMode === 'pcap' ? '▶ PCAP Panel' : '▶ Start'}
    </button>
    <button class="btn" onclick={() => serviceStore.getState().stop()}>Ⅱ Pause</button>
  </div>
</div>
