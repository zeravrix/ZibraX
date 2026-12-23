<script>
  import { Zap, Trash2, Download, Upload } from 'lucide-svelte';

  let {
    currentSettings,
    cacheStats,
    onToggle,
    onTrackClick,
    onStartDrag,
    onClearCache,
    onExportBackup,
    onImportBackup,
  } = $props();

  let backupInputEl = $state(null);

  function formatBytes(bytes) {
    const n = Number(bytes || 0);
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
    return `${(n / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }
</script>

<section class="settings-card">
  <div class="card-header">
    <div class="icon-wrap"><Zap size={18} /></div>
    <div>
      <h2 class="card-title">Performance & Storage</h2>
      <p class="card-subtitle">Memory buffer, download concurrency, unified disk cache, and backup.</p>
    </div>
  </div>

  <div class="slider-field">
    <div class="slider-meta">
      <div>
        <span class="slider-title">RAM Image Cache</span>
        <span class="slider-desc">Memory buffer for instant page rendering</span>
      </div>
      <span class="num-pill">{currentSettings.ram_cache_budget_mb} MB</span>
    </div>
    <div
      id="track-ram_cache_budget_mb"
      class="slider-bar"
      role="slider"
      tabindex="0"
      aria-label="RAM Image Cache"
      aria-valuemin="128"
      aria-valuemax="2048"
      aria-valuenow={currentSettings.ram_cache_budget_mb}
      onclick={(e) => onTrackClick(e, 'ram_cache_budget_mb', 128, 2048, 128)}
      onkeydown={() => {}}
    >
      <div class="slider-fill" style="width: {((currentSettings.ram_cache_budget_mb - 128) / (2048 - 128)) * 100}%"></div>
      <div
        class="slider-handle"
        role="presentation"
        style="left: {((currentSettings.ram_cache_budget_mb - 128) / (2048 - 128)) * 100}%"
        onmousedown={(e) => onStartDrag('ram_cache_budget_mb', 128, 2048, 128, e)}
      ></div>
    </div>
  </div>

  <div class="slider-field">
    <div class="slider-meta">
      <div>
        <span class="slider-title">Download Concurrency</span>
        <span class="slider-desc">Parallel network threads for chapters and covers</span>
      </div>
      <span class="num-pill">{currentSettings.max_concurrent_downloads} threads</span>
    </div>
    <div
      id="track-max_concurrent_downloads"
      class="slider-bar"
      role="slider"
      tabindex="0"
      aria-label="Download Concurrency"
      aria-valuemin="1"
      aria-valuemax="8"
      aria-valuenow={currentSettings.max_concurrent_downloads}
      onclick={(e) => onTrackClick(e, 'max_concurrent_downloads', 1, 8, 1)}
      onkeydown={() => {}}
    >
      <div class="slider-fill" style="width: {((currentSettings.max_concurrent_downloads - 1) / 7) * 100}%"></div>
      <div
        class="slider-handle"
        role="presentation"
        style="left: {((currentSettings.max_concurrent_downloads - 1) / 7) * 100}%"
        onmousedown={(e) => onStartDrag('max_concurrent_downloads', 1, 8, 1, e)}
      ></div>
    </div>
  </div>

  <div class="setting-toggle-row">
    <div>
      <span class="toggle-title">Continuous Chapter Flow</span>
      <span class="toggle-desc">Automatically transition to next chapter at the end of a chapter</span>
    </div>
    <button
      type="button"
      class="switch-control"
      class:checked={currentSettings.infinite_chapter_scroll}
      aria-label="Continuous Chapter Flow"
      onclick={() => onToggle('infinite_chapter_scroll')}
    >
      <div class="switch-dot"></div>
    </button>
  </div>

  <div class="slider-field">
    <div class="slider-meta">
      <div>
        <span class="slider-title">Maximum Cache Size</span>
        <span class="slider-desc">Unified disk cache budget (favourite metadata/covers kept; pages evicted oldest-first above limit)</span>
      </div>
      <span class="num-pill">
        {(currentSettings.max_cache_size_mb ?? 1024) >= 1024
          ? `${((currentSettings.max_cache_size_mb ?? 1024) / 1024).toFixed(1)} GB`
          : `${currentSettings.max_cache_size_mb ?? 1024} MB`}
      </span>
    </div>
    <div
      id="track-max_cache_size_mb"
      class="slider-bar"
      role="slider"
      tabindex="0"
      aria-label="Maximum Cache Size"
      aria-valuemin="100"
      aria-valuemax="4096"
      aria-valuenow={currentSettings.max_cache_size_mb ?? 1024}
      onclick={(e) => onTrackClick(e, 'max_cache_size_mb', 100, 4096, 100)}
      onkeydown={() => {}}
    >
      <div class="slider-fill" style="width: {Math.min(100, Math.max(0, (((currentSettings.max_cache_size_mb ?? 1024) - 100) / (4096 - 100)) * 100))}%"></div>
      <div
        class="slider-handle"
        role="presentation"
        style="left: {Math.min(100, Math.max(0, (((currentSettings.max_cache_size_mb ?? 1024) - 100) / (4096 - 100)) * 100))}%"
        onmousedown={(e) => onStartDrag('max_cache_size_mb', 100, 4096, 100, e)}
      ></div>
    </div>
  </div>

  <div class="setting-action-row">
    <div>
      <span class="toggle-title">Storage & Cache</span>
      <span class="toggle-desc">
        {#if cacheStats}
          Using {formatBytes(cacheStats.used_bytes)} of {formatBytes(cacheStats.max_bytes)} ({cacheStats.item_count} cached items)
        {:else}
          Purge cached page buffers, covers, and metadata
        {/if}
      </span>
    </div>
    <button type="button" class="clear-btn" onclick={onClearCache}>
      <Trash2 size={14} />
      <span>Clear Cache</span>
    </button>
  </div>

  <div class="setting-action-row">
    <div>
      <span class="toggle-title">Library & Settings Backup</span>
      <span class="toggle-desc">Export or restore your library database and settings as a .zip archive</span>
    </div>
    <div class="row-actions">
      <button type="button" class="action-secondary-btn" onclick={onExportBackup}>
        <Download size={14} />
        <span>Export</span>
      </button>
      <button type="button" class="action-secondary-btn" onclick={() => backupInputEl?.click()}>
        <Upload size={14} />
        <span>Import</span>
      </button>
      <input
        bind:this={backupInputEl}
        type="file"
        accept=".zip"
        class="hidden-file-input"
        onchange={onImportBackup}
      />
    </div>
  </div>
</section>
