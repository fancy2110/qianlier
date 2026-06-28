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
  title={`${method} ${record.host ?? ''}${path}`}
>
  <span class="method {method.toLowerCase()}">{method === 'DELETE' ? 'DEL' : method}</span>
  <span class="record-target">
    {#if !hideHost}
      <span class="host">{record.host}</span>
    {/if}
    <span class="path">{path}</span>
  </span>
  <span class="status {sc ? statusClass(sc) : ''}">{sc ? sc : '...'}</span>
  <span class="duration">{record.durationMs ?? 0}ms</span>
</button>
