<script lang="ts">
  import { onDestroy } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import { invoke } from '@tauri-apps/api/core';
  import type { TrafficDetail, ProxyTrafficDetail } from '$lib/types/traffic';

  interface CookieEntry {
    name: string;
    value: string;
    domain: string;
    path: string;
    expires: string;
    httpOnly: boolean;
    secure: boolean;
    sameSite: string;
    source: 'request' | 'response';
  }

  let selectedId = $state(trafficStore.getState().selectedId);
  let records = $state(trafficStore.getState().records);
  const _unsub = trafficStore.subscribe((s) => { selectedId = s.selectedId; records = s.records; });
  onDestroy(() => _unsub());
  let record = $derived(records.find(r => r.id === selectedId));

  let detail = $state<TrafficDetail | null>(null);
  let loading = $state(false);
  let error = $state('');
  let filter = $state('');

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

  function parseCookieHeader(raw: string, source: 'request' | 'response'): CookieEntry[] {
    if (!raw) return [];
    // Split by semicolon to get individual cookie pairs
    const parts = raw.split(';');
    const result: CookieEntry[] = [];
    let current: Partial<CookieEntry> = {};
    let inCookie = false;

    for (const part of parts) {
      const trimmed = part.trim();
      if (!trimmed) continue;

      const eqIdx = trimmed.indexOf('=');
      if (eqIdx === -1) continue;

      const key = trimmed.slice(0, eqIdx).trim().toLowerCase();
      const val = trimmed.slice(eqIdx + 1).trim();

      if (source === 'response' && key === 'path') {
        current.path = val;
      } else if (source === 'response' && key === 'domain') {
        current.domain = val;
      } else if (source === 'response' && key === 'expires') {
        current.expires = val;
      } else if (source === 'response' && key === 'samesite') {
        current.sameSite = val;
      } else if (source === 'response' && key === 'httponly') {
        current.httpOnly = true;
      } else if (source === 'response' && key === 'secure') {
        current.secure = true;
      } else {
        // This is a name=value cookie pair
        if (inCookie && current.name) {
          result.push({
            name: current.name,
            value: current.value ?? '',
            domain: current.domain ?? '',
            path: current.path ?? '/',
            expires: current.expires ?? '',
            httpOnly: current.httpOnly ?? false,
            secure: current.secure ?? false,
            sameSite: current.sameSite ?? '',
            source: current.source ?? source,
          });
        }
        current = {
          name: key,
          value: val,
          domain: '',
          path: '/',
          expires: '',
          httpOnly: false,
          secure: false,
          sameSite: '',
          source,
        };
        inCookie = true;
      }
    }

    if (inCookie && current.name) {
      result.push({
        name: current.name,
        value: current.value ?? '',
        domain: current.domain ?? '',
        path: current.path ?? '/',
        expires: current.expires ?? '',
        httpOnly: current.httpOnly ?? false,
        secure: current.secure ?? false,
        sameSite: current.sameSite ?? '',
        source: current.source ?? source,
      });
    }

    return result;
  }

  let reqHeaders = $derived((detail as ProxyTrafficDetail | null)?.request?.headers ?? {});
  let resHeaders = $derived((detail as ProxyTrafficDetail | null)?.response?.headers ?? {});

  let reqCookie = $derived((reqHeaders['cookie'] ?? reqHeaders['Cookie'] ?? []).join('; '));
  let setCookie = $derived(resHeaders['set-cookie'] ?? resHeaders['Set-Cookie'] ?? []);

  let reqCookies = $derived(parseCookieHeader(reqCookie, 'request'));
  let resCookies = $derived(setCookie.flatMap(value => parseCookieHeader(value, 'response')));

  let allCookies = $derived([...reqCookies, ...resCookies]);

  let filterRe = $derived.by(() => {
    if (!filter) return null;
    try { return new RegExp(filter, 'i'); } catch { return null; }
  });

  let filteredCookies = $derived(() => {
    if (!filterRe) return allCookies;
    return allCookies.filter(c =>
      filterRe.test(c.name) ||
      filterRe.test(c.value) ||
      filterRe.test(c.domain)
    );
  });

  function formatBool(v: boolean): string {
    return v ? '✓' : '—';
  }
</script>

{#if !record || record.type !== 'Proxy'}
  <div class="empty">Select a Proxy record to view cookies</div>
{:else if loading}
  <div class="empty">Loading cookies…</div>
{:else if error}
  <div class="empty text-red">Error: {error}</div>
{:else}
  <div class="cookies-tab">
    <div class="filter-bar">
      <input
        type="text"
        class="filter-input"
        placeholder="Filter cookies…"
        bind:value={filter}
      />
    </div>

    {#if filteredCookies().length === 0}
      <div class="empty text-sm">
        {#if reqCookie || setCookie}
          No matching cookies
        {:else}
          No cookies in this request/response
        {/if}
      </div>
    {:else}
      <div class="table-wrapper">
        <table class="cookies-table">
          <thead>
            <tr>
              <th>Name</th>
              <th>Value</th>
              <th>Domain</th>
              <th>Path</th>
              <th>Expires</th>
              <th>HttpOnly</th>
              <th>Secure</th>
              <th>Source</th>
            </tr>
          </thead>
          <tbody>
            {#each filteredCookies() as c}
              <tr>
                <td class="cookie-name">{c.name}</td>
                <td class="cookie-value">{c.value}</td>
                <td>{c.domain || '—'}</td>
                <td>{c.path || '—'}</td>
                <td class="cookie-expires">{c.expires || 'Session'}</td>
                <td class="cookie-bool">{formatBool(c.httpOnly)}</td>
                <td class="cookie-bool">{formatBool(c.secure)}</td>
                <td>
                  <span class="source-badge" class:req={c.source === 'request'} class:res={c.source === 'response'}>
                    {c.source === 'request' ? 'Request' : 'Response'}
                  </span>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>
{/if}

<style>
  .cookies-tab {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .filter-bar {
    display: flex;
    gap: 8px;
  }
  .filter-input {
    flex: 1;
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    background: var(--panel-soft);
    color: var(--text);
    font-size: 12px;
    outline: none;
  }
  .filter-input:focus {
    border-color: var(--blue);
  }
  .filter-input::placeholder {
    color: var(--text-dim);
  }
  .table-wrapper {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: auto;
  }
  .cookies-table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12px;
  }
  .cookies-table thead {
    position: sticky;
    top: 0;
    z-index: 1;
  }
  .cookies-table th {
    padding: 8px 10px;
    text-align: left;
    background: var(--panel);
    border-bottom: 1px solid var(--border);
    color: var(--text-dim);
    font-weight: 700;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    white-space: nowrap;
  }
  .cookies-table td {
    padding: 6px 10px;
    border-bottom: 1px solid rgba(255,255,255,0.04);
    vertical-align: top;
    font-family: var(--mono);
    font-size: 11px;
    word-break: break-all;
    max-width: 180px;
  }
  .cookies-table tr:hover td {
    background: rgba(255,255,255,0.02);
  }
  .cookie-name {
    color: var(--amber);
    font-weight: 700;
  }
  .cookie-value {
    color: var(--text);
  }
  .cookie-expires {
    color: var(--text-muted);
    font-size: 10px;
  }
  .cookie-bool {
    text-align: center;
  }
  .source-badge {
    display: inline-block;
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    font-size: 10px;
    font-weight: 700;
  }
  .source-badge.req {
    background: rgba(79, 140, 255, 0.2);
    color: var(--blue);
  }
  .source-badge.res {
    background: rgba(53, 208, 127, 0.2);
    color: var(--green);
  }
  .text-sm {
    font-size: 11px;
  }
  .text-red {
    color: var(--red);
  }
</style>
