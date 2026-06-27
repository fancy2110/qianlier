<script lang="ts">
  import type { TrafficRecord } from '$lib/types/traffic';

  let { record, selected = false, diffSelected = false, hideHost = false, onclick, oncontextmenu }: {
    record: TrafficRecord;
    selected?: boolean;
    diffSelected?: boolean;
    hideHost?: boolean;
    onclick?: (e: MouseEvent) => void;
    oncontextmenu?: (e: MouseEvent) => void;
  } = $props();

  let method = $derived(record.method || '');
  let path = $derived(record.path || '');
  let sc = $derived(record.statusCode);
  let size = $derived(record.responseSize);

  function statusClass(c: number): string {
    if (c >= 200 && c < 300) return 's2';
    if (c >= 300 && c < 400) return 's3';
    if (c >= 400 && c < 500) return 's4';
    if (c >= 500) return 's5';
    return '';
  }

  function formatSize(s: number | undefined): string {
    if (!s) return '';
    if (s < 1024) return `${s} B`;
    if (s < 1048576) return `${(s / 1024).toFixed(1)} KB`;
    return `${(s / 1048576).toFixed(1)} MB`;
  }
</script>

<button
  class="record-row"
  class:compact={hideHost}
  class:selected={selected}
  class:diff-selected={diffSelected}
  onclick={(e) => onclick?.(e)}
  oncontextmenu={(e) => { e.preventDefault(); oncontextmenu?.(e); }}
>
  <span class="method {method.toLowerCase()}">{method === 'DELETE' ? 'DEL' : method}</span>
  <span class="record-main">
    <span class="record-primary">
      {#if !hideHost}
        <span class="host">{record.host}</span>
      {/if}
      <span class="path">{path}</span>
    </span>
    <span class="record-extra">
      {#if record.graphqlOperation}
        <span class="gql-badge">GQL</span>
      {/if}
      <span>{record.tlsEnabled ? 'TLS' : 'Plain'}</span>
      <span>{record.protocol}</span>
      <span>{size ? formatSize(size) : '0 B'}</span>
    </span>
  </span>
  <span class="record-meta">
    <span class="status {sc ? statusClass(sc) : ''}">{sc ? sc : '...'}</span>
    <span class="duration">{record.durationMs ?? 0}ms</span>
  </span>
</button>
