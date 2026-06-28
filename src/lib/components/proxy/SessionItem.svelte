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

  let method = $derived(record.method || '—');
  let host = $derived(record.host || '');
  let path = $derived(record.path || '');
  let sc = $derived(record.statusCode);

  function formatSize(size: number | undefined): string {
    if (size === undefined) return '—';
    if (size < 1024) return `${size} B`;
    if (size < 1024 * 1024) return `${(size / 1024).toFixed(size < 10240 ? 1 : 0)}K`;
    return `${(size / (1024 * 1024)).toFixed(1)}M`;
  }

  function formatDuration(duration: number | undefined): string {
    if (duration === undefined) return '—';
    if (duration < 1000) return `${duration}ms`;
    return `${(duration / 1000).toFixed(1)}s`;
  }

  function statusClass(c: number): string {
    if (c >= 200 && c < 300) return 's2';
    if (c >= 300 && c < 400) return 's3';
    if (c >= 400 && c < 500) return 's4';
    if (c >= 500) return 's5';
    return '';
  }
</script>

<button
  class="record-row"
  class:compact={hideHost}
  class:selected={selected}
  class:diff-selected={diffSelected}
  onclick={(e) => onclick?.(e)}
  oncontextmenu={(e) => { e.preventDefault(); oncontextmenu?.(e); }}
  title={`${method} ${host}${path}`}
>
  <span class="method session-method {method.toLowerCase()}">{method}</span>
  <span class="record-target">
    {#if !hideHost}
      <span class="host">{host}</span><!--
   -->{/if}<span class="path">{path}</span>
  </span>
  <span class="status {sc ? statusClass(sc) : ''}">{sc ?? '—'}</span>
  <span class="session-size numeric">{formatSize(record.responseSize)}</span>
  <span class="session-time numeric">{formatDuration(record.durationMs)}</span>
</button>
