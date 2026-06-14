<script lang="ts">
  let { onsettings }: { onsettings?: () => void } = $props();
</script>

<div class="titlebar" data-tauri-drag-region>
  <div class="window-dots" aria-hidden="true">
    <span class="window-dot red"></span>
    <span class="window-dot yellow"></span>
    <span class="window-dot green"></span>
  </div>
  <span class="title">Qianlier Network Inspector</span>
  <div class="title-actions" data-tauri-drag-region="false">
    <button class="icon-button" aria-label="Toggle theme">
      ◐
    </button>
    <button class="icon-button" aria-label="Settings" onclick={onsettings}>
      ⚙
    </button>
  </div>
</div>
