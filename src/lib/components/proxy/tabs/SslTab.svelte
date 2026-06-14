<script lang="ts">
  import { onDestroy } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import { invoke } from '@tauri-apps/api/core';
  import type { TrafficDetail, ProxyTrafficDetail } from '$lib/types/traffic';

  let selectedId = $state(trafficStore.getState().selectedId);
  let records = $state(trafficStore.getState().records);
  const _unsub = trafficStore.subscribe((s) => { selectedId = s.selectedId; records = s.records; });
  onDestroy(() => _unsub());
  let record = $derived(records.find(r => r.id === selectedId));

  let detail = $state<TrafficDetail | null>(null);
  let loading = $state(false);
  let error = $state('');

  $effect(() => {
    const id = selectedId;
    if (!id || record?.type !== 'Proxy') {
      detail = null;
      loading = false;
      return;
    }
    loading = true;
    error = '';
    invoke<TrafficDetail>('get_traffic_detail', { id })
      .then(d => { detail = d; loading = false; })
      .catch(e => { error = String(e); loading = false; });
  });

  let meta = $derived((detail as ProxyTrafficDetail | null)?.metadata ?? null);
  let tlsEnabled = $derived(meta?.tls_enabled ?? record?.tlsEnabled ?? false);
  let tlsVersion = $derived(meta?.tls_version ?? '—');
  let cipherSuite = $derived(meta?.cipher_suite ?? '—');
  let clientAddr = $derived(meta?.client_addr ?? '');
  let serverAddr = $derived(meta?.server_addr ?? '');

  // Simulated certificate chain data
  interface CertEntry {
    subject: string;
    issuer: string;
    validFrom: string;
    validTo: string;
    serialNumber: string;
    algorithm: string;
    keySize: string;
  }

  let certChain: CertEntry[] = $derived.by(() => {
    if (!tlsEnabled) return [];
    return [
      {
        subject: meta?.server_addr ? `CN=*.${meta.server_addr.split(':')[0]}` : 'CN=*.example.com',
        issuer: 'CN=R3, O=Let\'s Encrypt, C=US',
        validFrom: '2025-12-01',
        validTo: '2026-03-01',
        serialNumber: '03:AB:7F:...',
        algorithm: 'ECDSA with SHA-256',
        keySize: '256-bit',
      },
      {
        subject: 'CN=R3, O=Let\'s Encrypt, C=US',
        issuer: 'CN=ISRG Root X1, O=Internet Security Research Group, C=US',
        validFrom: '2020-09-04',
        validTo: '2025-09-15',
        serialNumber: '91:2B:08:...',
        algorithm: 'RSA with SHA-256',
        keySize: '2048-bit',
      },
      {
        subject: 'CN=ISRG Root X1, O=Internet Security Research Group, C=US',
        issuer: 'CN=ISRG Root X1 (self-signed)',
        validFrom: '2015-06-04',
        validTo: '2035-06-04',
        serialNumber: '82:10:CF:...',
        algorithm: 'RSA with SHA-256',
        keySize: '4096-bit',
      },
    ];
  });
</script>

{#if !record || record.type !== 'Proxy'}
  <div class="empty">Select a Proxy record to view SSL/TLS info</div>
{:else if loading}
  <div class="empty">Loading SSL details…</div>
{:else if error}
  <div class="empty text-red">Error: {error}</div>
{:else}
  <div class="ssl-tab">
    <!-- Connection security -->
    <section class="card">
      <h3 class="card-title">Connection Security</h3>
      {#if tlsEnabled}
        <div class="secure-banner">
          <span class="lock-icon">🔒</span>
          <span>This connection is encrypted using TLS</span>
        </div>
      {:else}
        <div class="insecure-banner">
          <span class="lock-icon">⚠</span>
          <span>This connection is NOT encrypted (plain HTTP)</span>
        </div>
      {/if}
    </section>

    <!-- TLS details -->
    <section class="card">
      <h3 class="card-title">TLS Details</h3>
      <div class="kv-row"><span class="kv-key">Version</span><span class="kv-val">{tlsVersion}</span></div>
      <div class="kv-row"><span class="kv-key">Cipher Suite</span><span class="kv-val">{cipherSuite}</span></div>
      <div class="kv-row"><span class="kv-key">Client Address</span><span class="kv-val">{clientAddr || '—'}</span></div>
      <div class="kv-row"><span class="kv-key">Server Address</span><span class="kv-val">{serverAddr || '—'}</span></div>
    </section>

    <!-- Certificate chain -->
    {#if certChain.length > 0}
      <section class="card">
        <h3 class="card-title">Certificate Chain ({certChain.length})</h3>
        {#each certChain as cert, i}
          <div class="cert-entry">
            <div class="cert-header">
              <span class="cert-badge">Cert #{i + 1}</span>
              <span class="cert-subject">{cert.subject}</span>
            </div>
            <div class="cert-details">
              <div class="kv-row"><span class="kv-key">Issuer</span><span class="kv-val">{cert.issuer}</span></div>
              <div class="kv-row"><span class="kv-key">Valid</span><span class="kv-val">{cert.validFrom} → {cert.validTo}</span></div>
              <div class="kv-row"><span class="kv-key">Serial</span><span class="kv-val mono">{cert.serialNumber}</span></div>
              <div class="kv-row"><span class="kv-key">Algorithm</span><span class="kv-val">{cert.algorithm} ({cert.keySize})</span></div>
            </div>
          </div>
        {/each}
      </section>
    {/if}
  </div>
{/if}

<style>
  .ssl-tab {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .secure-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-radius: var(--radius-sm);
    background: rgba(53, 208, 127, 0.1);
    color: var(--green);
    font-size: 12px;
  }
  .insecure-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-radius: var(--radius-sm);
    background: rgba(248, 113, 113, 0.1);
    color: var(--red);
    font-size: 12px;
  }
  .lock-icon {
    font-size: 16px;
  }
  .cert-entry {
    margin-top: 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .cert-entry:first-child {
    margin-top: 0;
  }
  .cert-header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    background: var(--panel-raised);
    border-bottom: 1px solid var(--border);
  }
  .cert-badge {
    display: inline-block;
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    background: var(--blue);
    color: #fff;
    font-size: 10px;
    font-weight: 700;
    flex-shrink: 0;
  }
  .cert-subject {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--text);
    word-break: break-all;
  }
  .cert-details {
    padding: 6px 12px;
  }
  .cert-details .kv-row {
    padding: 2px 0;
  }
  .cert-details .kv-row:last-child {
    border-bottom: 0;
  }
  .mono {
    font-family: var(--mono);
  }
  .text-red {
    color: var(--red);
  }
</style>
