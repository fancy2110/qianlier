<script lang="ts">
  import type { BodyRecord } from '$lib/types/traffic';
  import { bodyContentDataUrl, bodyForMode, bodyRecordText } from '$lib/utils/bodyContent';

  let {
    body,
    contentType,
    emptyText = 'No body',
  }: {
    body: BodyRecord | null;
    contentType: string | null;
    emptyText?: string;
  } = $props();

  let viewMode = $state<'pretty' | 'raw' | 'hex'>('pretty');
  let mimeType = $derived(contentType?.split(';')[0].trim() ?? '');
  let hasBody = $derived(!!body && (body.size > 0 || !!bodyRecordText(body)));
  let imageUrl = $derived(
    body && mimeType.startsWith('image/')
      ? bodyContentDataUrl(body.content, mimeType)
      : '',
  );
</script>

{#if hasBody && body}
  <div class="body-viewer">
    <div class="body-toolbar">
      <span>{contentType || 'Unknown content type'}</span>
      <span>{body.size} bytes</span>
      {#if body.encoding}<span>{body.encoding}</span>{/if}
      <div class="body-modes" aria-label="Body view mode">
        {#each ['pretty', 'raw', 'hex'] as mode}
          <button
            class:active={viewMode === (mode as typeof viewMode)}
            onclick={() => viewMode = mode as typeof viewMode}
          >{mode}</button>
        {/each}
      </div>
    </div>

    {#if imageUrl && viewMode === 'pretty'}
      <div class="image-preview">
        <img src={imageUrl} alt="Captured response body" />
      </div>
    {:else}
      <pre class="body-content"><code>{bodyForMode(body.content, viewMode, contentType)}</code></pre>
    {/if}

    {#if body.truncated}
      <div class="body-notice">Body truncated at the configured capture limit.</div>
    {/if}
  </div>
{:else}
  <div class="detail-empty">{emptyText}</div>
{/if}
