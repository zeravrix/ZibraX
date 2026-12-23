<script>
  import { BookOpen } from 'lucide-svelte';

  let { currentSettings, onSelectField, onToggle, onTrackClick, onStartDrag } = $props();

  const readerModes = [
    { id: 'Vertical', label: 'Webtoon' },
    { id: 'Single', label: 'Single Page' },
    { id: 'Double', label: 'Double Spread' },
    { id: 'Auto', label: 'Auto Detect' },
  ];

  const readingDirections = [
    { id: 'LTR', label: 'Left to Right (LTR)' },
    { id: 'RTL', label: 'Right to Left (RTL)' },
  ];
</script>

<section class="settings-card">
  <div class="card-header">
    <div class="icon-wrap"><BookOpen size={18} /></div>
    <div>
      <h2 class="card-title">Reader Engine & Layout</h2>
      <p class="card-subtitle">Reading format, page gaps, and scaling options.</p>
    </div>
  </div>

  <div class="field-block">
    <span class="field-label">Default Reading Mode</span>
    <div class="segmented-bar">
      {#each readerModes as mode (mode.id)}
        <button
          type="button"
          class="seg-btn"
          class:active={currentSettings.reader_mode === mode.id}
          onclick={() => onSelectField('reader_mode', mode.id)}
        >
          <span>{mode.label}</span>
        </button>
      {/each}
    </div>
  </div>

  <div class="field-block">
    <span class="field-label">Reading Direction</span>
    <div class="segmented-bar">
      {#each readingDirections as dir (dir.id)}
        <button
          type="button"
          class="seg-btn"
          class:active={currentSettings.reading_direction === dir.id}
          onclick={() => onSelectField('reading_direction', dir.id)}
        >
          <span>{dir.label}</span>
        </button>
      {/each}
    </div>
  </div>

  <div class="slider-field">
    <div class="slider-meta">
      <div>
        <span class="slider-title">Page Seam Gap</span>
        <span class="slider-desc">Distance between continuous webtoon slices</span>
      </div>
      <span class="num-pill">{currentSettings.seam_trim_px} px</span>
    </div>
    <div
      id="track-seam_trim_px"
      class="slider-bar"
      role="slider"
      tabindex="0"
      aria-label="Page Seam Gap"
      aria-valuemin="0"
      aria-valuemax="32"
      aria-valuenow={currentSettings.seam_trim_px}
      onclick={(e) => onTrackClick(e, 'seam_trim_px', 0, 32, 2)}
      onkeydown={() => {}}
    >
      <div class="slider-fill" style="width: {(currentSettings.seam_trim_px / 32) * 100}%"></div>
      <div
        class="slider-handle"
        role="presentation"
        style="left: {(currentSettings.seam_trim_px / 32) * 100}%"
        onmousedown={(e) => onStartDrag('seam_trim_px', 0, 32, 2, e)}
      ></div>
    </div>
  </div>

  <div class="setting-toggle-row">
    <div>
      <span class="toggle-title">Fit to Width</span>
      <span class="toggle-desc">Automatically scale webtoon images to match window width</span>
    </div>
    <button
      type="button"
      class="switch-control"
      class:checked={currentSettings.fit_to_width}
      aria-label="Fit to Width"
      onclick={() => onToggle('fit_to_width')}
    >
      <div class="switch-dot"></div>
    </button>
  </div>

  <div class="setting-toggle-row">
    <div>
      <span class="toggle-title">Auto-Crop Scan Margins</span>
      <span class="toggle-desc">Trim excessive whitespace around scanned manga pages</span>
    </div>
    <button
      type="button"
      class="switch-control"
      class:checked={currentSettings.auto_crop_margins}
      aria-label="Auto-Crop Scan Margins"
      onclick={() => onToggle('auto_crop_margins')}
    >
      <div class="switch-dot"></div>
    </button>
  </div>
</section>
