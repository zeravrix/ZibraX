<script>
  import { Palette, Check } from 'lucide-svelte';
  import { PALETTE_THEMES, THEME_OPTIONS } from '../../utils/theme.js';

  let { currentSettings, onSelectPalette, onSelectTheme, onSelectAnimation } = $props();

  const paletteList = [
    { id: 'Totoro', key: 'totoro' },
    { id: 'Monet', key: 'monet' },
    { id: 'Miku', key: 'miku' },
    { id: 'Mion', key: 'mion' },
    { id: 'Itsuka', key: 'itsuka' },
    { id: 'Mamimi', key: 'mamimi' },
    { id: 'Asuka', key: 'asuka' },
    { id: 'Sakura', key: 'sakura' },
    { id: 'Expressive', key: 'expressive' },
    { id: 'Rikka', key: 'rikka' },
    { id: 'Kanade', key: 'kanade' },
    { id: 'AmoledVoid', key: 'amoledvoid' },
    { id: 'HighContrast', key: 'highcontrast' },
  ].map((p) => ({
    ...p,
    name: PALETTE_THEMES[p.key].name,
    color: PALETTE_THEMES[p.key].accent,
  }));

  const animationLevels = [
    { id: 'Smooth', label: 'Smooth Motion' },
    { id: 'Reduced', label: 'Reduced' },
    { id: 'Off', label: 'No Motion' },
  ];

  function previewColors(modeId) {
    const key = String(currentSettings?.color_theme || 'totoro').toLowerCase();
    const pal = PALETTE_THEMES[key] || PALETTE_THEMES.totoro;
    if (modeId === 'Amoled') return { bg: '#000000', rail: '#07080a', card: '#14161c', line: 'rgba(255,255,255,0.16)' };
    if (modeId === 'Light') return { bg: pal.lightBg, rail: '#ffffff', card: pal.lightRaised, line: 'rgba(15,23,42,0.16)' };
    return { bg: pal.darkBg, rail: pal.darkSurface, card: pal.darkRaised, line: 'rgba(255,255,255,0.18)' };
  }
</script>

<section class="settings-card">
  <div class="card-header">
    <div class="icon-wrap"><Palette size={18} /></div>
    <div>
      <h2 class="card-title">Appearance</h2>
      <p class="card-subtitle">Choose your color accent and background atmosphere.</p>
    </div>
  </div>

  <div class="field-block">
    <span class="field-label">Accent Palette</span>
    <div class="palette-grid">
      {#each paletteList as p (p.id)}
        {@const isActive = String(currentSettings.color_theme || 'Totoro').toLowerCase() === p.id.toLowerCase()}
        <button
          type="button"
          class="palette-btn"
          class:active={isActive}
          onclick={() => onSelectPalette(p.id)}
        >
          <span class="color-dot" style="background: {p.color}"></span>
          <span class="color-label">{p.name}</span>
          {#if isActive}
            <Check size={14} class="check-icon" />
          {/if}
        </button>
      {/each}
    </div>
  </div>

  <div class="field-block">
    <span class="field-label">Display Theme</span>
    <div class="theme-mode-grid">
      {#each THEME_OPTIONS as mode (mode.id)}
        {@const isSelected = String(currentSettings.theme || 'Dark').toLowerCase() === mode.id.toLowerCase()}
        {@const darkP = previewColors(mode.id === 'Auto' ? 'Dark' : mode.id)}
        {@const lightP = previewColors('Light')}
        <button
          type="button"
          class="theme-card"
          class:selected={isSelected}
          onclick={() => onSelectTheme(mode.id)}
        >
          <div class="mini-ui" style="background: {darkP.bg}">
            {#if mode.id === 'Auto'}
              <div class="mini-half" style="background: {darkP.bg}">
                <div class="mini-rail" style="background: {darkP.rail}"></div>
                <div class="mini-body">
                  <div class="mini-bar" style="background: {darkP.line}"></div>
                  <div class="mini-cards">
                    <span style="background: {darkP.card}"></span>
                    <span style="background: {darkP.card}"></span>
                  </div>
                </div>
              </div>
              <div class="mini-half" style="background: {lightP.bg}">
                <div class="mini-body">
                  <div class="mini-pill" style="background: var(--z-accent)"></div>
                  <div class="mini-cards">
                    <span style="background: {lightP.card}"></span>
                    <span style="background: {lightP.card}"></span>
                  </div>
                </div>
              </div>
            {:else}
              <div class="mini-rail" style="background: {darkP.rail}">
                <span class="mini-dot" style="background: var(--z-accent)"></span>
                <span class="mini-dot" style="background: {darkP.line}"></span>
                <span class="mini-dot" style="background: {darkP.line}"></span>
              </div>
              <div class="mini-body">
                <div class="mini-top">
                  <div class="mini-bar" style="background: {darkP.line}"></div>
                  <div class="mini-pill" style="background: var(--z-accent)"></div>
                </div>
                <div class="mini-cards">
                  <span style="background: {darkP.card}"></span>
                  <span style="background: {darkP.card}"></span>
                  <span style="background: {darkP.card}"></span>
                </div>
              </div>
            {/if}
          </div>
          <div class="theme-info">
            <div class="theme-row">
              <span class="theme-name">{mode.label}</span>
              {#if isSelected}
                <span class="active-badge">Active</span>
              {/if}
            </div>
            <span class="theme-desc">{mode.desc}</span>
          </div>
        </button>
      {/each}
    </div>
  </div>

  <div class="field-block">
    <span class="field-label">Motion & Animations</span>
    <div class="segmented-bar">
      {#each animationLevels as lvl (lvl.id)}
        <button
          type="button"
          class="seg-btn"
          class:active={(currentSettings.animation_level || 'Smooth') === lvl.id || (lvl.id === 'Smooth' && currentSettings.animation_level === 'Full')}
          onclick={() => onSelectAnimation(lvl.id)}
        >
          <span>{lvl.label}</span>
        </button>
      {/each}
    </div>
  </div>
</section>
