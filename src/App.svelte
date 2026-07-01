<script lang="ts">
  import { onMount } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import { serviceStore } from '$lib/stores/serviceStore';
  import TitleBar from '$lib/components/TitleBar.svelte';
  import Toolbar from '$lib/components/Toolbar.svelte';
  import StatusBar from '$lib/components/StatusBar.svelte';
  import ProxyPanel from '$lib/components/proxy/ProxyPanel.svelte';
  import PcapPanel from '$lib/components/pcap/PcapPanel.svelte';
  import VpnPanel from '$lib/components/vpn/VpnPanel.svelte';
  import SettingsPage from '$lib/components/SettingsPage.svelte';
  import BreakpointDialog from '$lib/components/BreakpointDialog.svelte';

  type Mode = 'proxy' | 'pcap' | 'vpn';
  let mode: Mode = $state('proxy');
  let showSettings = $state(false);

  onMount(() => {
    trafficStore.getState().startListening();
    serviceStore.getState().startListening();

    return serviceStore.subscribe((s) => {
      if (s.currentMode) mode = s.currentMode;
    });
  });
</script>

<div class="flex flex-col h-screen bg-[var(--color-bg)]">
  <TitleBar onsettings={() => showSettings = true} />
  <Toolbar />
  <main class="flex-1 overflow-hidden">
    {#if mode === 'proxy'}
      <ProxyPanel />
    {:else if mode === 'pcap'}
      <PcapPanel />
    {:else if mode === 'vpn'}
      <VpnPanel />
    {/if}
  </main>
  <StatusBar />

  {#if showSettings}
    <SettingsPage onclose={() => showSettings = false} />
  {/if}
  <BreakpointDialog />
</div>
