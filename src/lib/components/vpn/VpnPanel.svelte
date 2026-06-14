<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { vpnStore, type VpnStatus } from '$lib/stores/vpnStore';

  let status = $state<VpnStatus | null>(vpnStore.getState().status);
  let loading = $state(vpnStore.getState().loading);
  let error = $state(vpnStore.getState().error);

  const unsubscribe = vpnStore.subscribe((s) => {
    status = s.status;
    loading = s.loading;
    error = s.error;
  });

  onMount(() => {
    vpnStore.getState().startPolling();
  });

  onDestroy(() => {
    unsubscribe();
    vpnStore.getState().stopPolling();
  });
</script>

<div class="mode-panel scrollable">
  {#if loading && !status}
    <div class="empty">Loading VPN status…</div>
  {:else if error && !status}
    <div class="empty text-red">Error: {error}</div>
  {:else}
    <!-- Speed Dashboard -->
    <div class="metric-grid">
      <div class="metric-card">
        <div class="metric-value green">{status?.metrics.upload_speed.toFixed(1) ?? '0.0'}<span>MB/s</span></div>
        <div class="metric-label">↑ Upload Speed</div>
      </div>
      <div class="metric-card">
        <div class="metric-value blue">{status?.metrics.download_speed.toFixed(1) ?? '0.0'}<span>MB/s</span></div>
        <div class="metric-label">↓ Download Speed</div>
      </div>
      <div class="metric-card">
        <div class="metric-value cyan">{status?.metrics.active_connections ?? 0}</div>
        <div class="metric-label">Active Connections</div>
      </div>
      <div class="metric-card">
        <div class="metric-value violet">{status?.metrics.total_data.toFixed(1) ?? '0.0'}<span>GB</span></div>
        <div class="metric-label">Total Data</div>
      </div>
    </div>

    <!-- Tunnel Cards -->
    {#if status?.interfaces && status.interfaces.length > 0}
      <div class="section-label">Tunnels</div>
      <div class="card-grid">
        {#each status.interfaces as iface}
          <div class="card">
            <div class="flex justify-between items-center mb-2">
              <span class="font-semibold text-xs">🔒 {iface.protocol} — {iface.name}</span>
              <span class="pill" class:success={iface.status === 'Active'} class:muted={iface.status !== 'Active'}>
                {iface.status}
              </span>
            </div>
            <div class="inline-meta">
              {#if iface.endpoint !== '—'}<span>Endpoint: {iface.endpoint}</span>{/if}
              {#if iface.encryption !== '—'}<span>Encryption: {iface.encryption}</span>{/if}
              <span>Handshake: {iface.handshake}</span>
              {#if iface.transfer !== '—'}<span class="text-[var(--color-green)]">Transfer: {iface.transfer}</span>{/if}
            </div>
            {#if iface.warning}
              <div class="danger-text mt-1">{iface.warning}</div>
            {/if}
          </div>
        {/each}
      </div>
    {/if}

    <!-- Active Connections -->
    {#if status?.connections && status.connections.length > 0}
      <div class="section-label">Active Connections</div>
      <div class="connection-list">
        {#each status.connections as conn}
          <div class="connection-row" class:warning={!!conn.tunnel.includes('⚠')}>
            <span class="font-mono">{conn.source}</span>
            <span class="font-mono">{conn.destination}</span>
            <span class="pill {conn.protocol === 'TCP' ? 'success' : ''}">{conn.protocol}</span>
            <span class="font-mono text-right text-[var(--color-text-dim)]">{conn.transferred}</span>
            <span class="text-right text-[10px] text-[var(--color-green)]">{conn.tunnel}</span>
          </div>
        {/each}
      </div>
    {:else if status?.interfaces && status.interfaces.length > 0 && status.interfaces[0].status === 'Active'}
      <div class="section-label">Active Connections</div>
      <div class="connection-list">
        <div class="text-[var(--color-text-dim)] px-3 py-2 text-[11px]">Connection tracking requires active traffic through VPN tunnel.</div>
      </div>
    {/if}

    <!-- DNS Resolution -->
    {#if status?.dns && status.dns.length > 0}
      <div class="section-label">DNS Resolution</div>
      <div class="dns-grid">
        {#each status.dns as entry}
          <div class="dns-card" class:danger={entry.leaked}>
            <div class="font-mono">{entry.domain} → {entry.resolved}</div>
            <span>{entry.leaked ? '⚠ Leaked via ' + entry.via : '✓ via ' + entry.via}</span>
          </div>
        {/each}
      </div>
    {/if}
  {/if}
</div>
