<script>
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { appState, updateSettings, loadSettings, notify } from '../stores/app.svelte.js';
  import { Palette, BookOpen, Zap, ShieldCheck, Info, Settings as SettingsIcon } from 'lucide-svelte';
  import AppearanceSettings from './settings/AppearanceSettings.svelte';
  import ReaderSettings from './settings/ReaderSettings.svelte';
  import StorageSettings from './settings/StorageSettings.svelte';
  import SourcesSettings from './settings/SourcesSettings.svelte';
  import AboutSettings from './settings/AboutSettings.svelte';

  const categories = [
    { id: 'appearance', label: 'Appearance', icon: Palette },
    { id: 'reader', label: 'Reader', icon: BookOpen },
    { id: 'storage', label: 'Performance & Storage', icon: Zap },
    { id: 'sources', label: 'Content & Sources', icon: ShieldCheck },
    { id: 'about', label: 'About', icon: Info },
  ];

  let activeCategory = $state('appearance');
  let currentSettings = $state(null);
  let customDomainsText = $state('');
  let cacheStats = $state(null);

  onMount(async () => {
    if (!appState.settings) {
      await loadSettings();
    }
    if (appState.settings) {
      currentSettings = JSON.parse(JSON.stringify(appState.settings));
      syncCustomDomainsText(currentSettings);
    }
    await refreshCacheStats();
  });

  async function refreshCacheStats() {
    try {
      cacheStats = await invoke('get_cache_stats');
    } catch (_) {}
  }

  async function save() {
    if (appState.settings?.pinned_source_ids) {
      currentSettings.pinned_source_ids = [...appState.settings.pinned_source_ids];
    }
    await updateSettings(currentSettings);
    await refreshCacheStats();
  }

  async function selectField(field, val) {
    if (!currentSettings) return;
    currentSettings[field] = val;
    await save();
  }

  async function toggleSetting(field) {
    if (!currentSettings) return;
    currentSettings[field] = !currentSettings[field];
    await save();
  }

  async function handleClearCache() {
    try {
      await invoke('clear_caches');
      await refreshCacheStats();
      notify('Image RAM and disk caches cleared');
    } catch (e) {
      notify('Failed to clear caches: ' + e);
    }
  }

  async function handleExportBackup() {
    try {
      const res = await invoke('export_backup');
      const raw = atob(res.base64);
      const arr = new Uint8Array(raw.length);
      for (let i = 0; i < raw.length; i++) arr[i] = raw.charCodeAt(i);
      const blob = new Blob([arr], { type: 'application/zip' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = res.file_name || 'zibra-backup.zip';
      a.click();
      URL.revokeObjectURL(url);
      notify(`Backup saved to ${res.path}`);
    } catch (e) {
      notify('Backup export failed: ' + e);
    }
  }

  async function handleImportBackup(e) {
    const file = e.target?.files?.[0];
    if (!file) return;
    try {
      const buf = await file.arrayBuffer();
      const restored = await invoke('import_backup_bytes', { bytes: Array.from(new Uint8Array(buf)) });
      const fresh = await invoke('get_settings');
      appState.settings = fresh;
      currentSettings = JSON.parse(JSON.stringify(fresh));
      syncCustomDomainsText(currentSettings);
      await refreshCacheStats();
      notify(`Restored ${restored} backup files. Restart app if library changes don't appear immediately.`);
    } catch (err) {
      notify('Backup restore failed: ' + err);
    } finally {
      e.target.value = '';
    }
  }

  function syncCustomDomainsText(settings) {
    const map = settings?.custom_source_domains || {};
    customDomainsText = Object.entries(map)
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([k, v]) => `${k}=${v}`)
      .join('\n');
  }

  async function saveCustomDomains() {
    if (!currentSettings) return;
    const nextMap = {};
    for (const rawLine of customDomainsText.split(/\r?\n/)) {
      const line = rawLine.trim();
      if (!line || line.startsWith('#')) continue;
      const eq = line.indexOf('=');
      if (eq <= 0) {
        notify(`Invalid format "${line}" — expected SOURCE_ID=domain`);
        return;
      }
      const id = line.slice(0, eq).trim();
      const domain = line.slice(eq + 1).trim();
      if (!id || !domain) {
        notify(`Invalid entry "${line}" — source ID and domain cannot be empty`);
        return;
      }
      nextMap[id] = domain;
    }
    currentSettings.custom_source_domains = nextMap;
    syncCustomDomainsText(currentSettings);
    await save();
    const count = Object.keys(nextMap).length;
    notify(count > 0 ? `Saved ${count} custom source domain(s)` : 'Cleared custom source domains');
  }

  function handleTrackClick(e, field, min, max, step) {
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    let val = min + ratio * (max - min);
    if (step) val = Math.round(val / step) * step;
    selectField(field, Number(val));
  }

  function startSliderDrag(field, min, max, step, e) {
    e.preventDefault();
    e.stopPropagation();
    const onMove = (ev) => {
      const track = document.getElementById(`track-${field}`);
      if (!track) return;
      const rect = track.getBoundingClientRect();
      const ratio = Math.max(0, Math.min(1, (ev.clientX - rect.left) / rect.width));
      let val = min + ratio * (max - min);
      if (step) val = Math.round(val / step) * step;
      selectField(field, Number(val));
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  }
</script>

<div class="settings-shell">
  <aside class="settings-sidebar">
    <div class="sidebar-title-row">
      <SettingsIcon size={20} class="title-icon" />
      <h1 class="sidebar-title">Settings</h1>
    </div>

    <nav class="cat-list" aria-label="Settings categories">
      {#each categories as cat (cat.id)}
        {@const Icon = cat.icon}
        <button
          type="button"
          class="cat-btn"
          class:active={activeCategory === cat.id}
          onclick={() => (activeCategory = cat.id)}
        >
          <Icon size={16} />
          <span>{cat.label}</span>
        </button>
      {/each}
    </nav>
  </aside>

  <div class="settings-content">
    {#if currentSettings}
      <div class="settings-sections">
        {#if activeCategory === 'appearance'}
          <AppearanceSettings
            {currentSettings}
            onSelectPalette={(id) => selectField('color_theme', id)}
            onSelectTheme={(id) => selectField('theme', id)}
            onSelectAnimation={(id) => selectField('animation_level', id)}
          />
        {:else if activeCategory === 'reader'}
          <ReaderSettings
            {currentSettings}
            onSelectField={selectField}
            onToggle={toggleSetting}
            onTrackClick={handleTrackClick}
            onStartDrag={startSliderDrag}
          />
        {:else if activeCategory === 'storage'}
          <StorageSettings
            {currentSettings}
            {cacheStats}
            onToggle={toggleSetting}
            onTrackClick={handleTrackClick}
            onStartDrag={startSliderDrag}
            onClearCache={handleClearCache}
            onExportBackup={handleExportBackup}
            onImportBackup={handleImportBackup}
          />
        {:else if activeCategory === 'sources'}
          <SourcesSettings
            {currentSettings}
            bind:customDomainsText
            onToggle={toggleSetting}
            onSaveServers={async () => { await save(); notify('Server settings saved'); }}
            onSaveDomains={saveCustomDomains}
          />
        {:else if activeCategory === 'about'}
          <AboutSettings />
        {/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .settings-shell {
    flex: 1;
    height: 100vh;
    display: flex;
    overflow: hidden;
    background: var(--z-bg);
  }

  .settings-sidebar {
    width: 220px;
    flex-shrink: 0;
    height: 100vh;
    border-right: 1px solid var(--z-border);
    background: var(--z-surface);
    padding: var(--z-space-5) var(--z-space-3);
    display: flex;
    flex-direction: column;
    gap: var(--z-space-4);
  }

  .sidebar-title-row {
    display: flex;
    align-items: center;
    gap: var(--z-space-2);
    padding: 0 var(--z-space-2);
  }

  .sidebar-title {
    font-size: var(--z-text-lg);
    font-weight: 700;
    color: var(--z-text);
    letter-spacing: -0.2px;
  }

  :global(.title-icon) {
    color: var(--z-accent);
  }

  .cat-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .cat-btn {
    display: flex;
    align-items: center;
    justify-content: flex-start;
    gap: 10px;
    padding: 9px 12px;
    border-radius: var(--z-radius-md);
    font-size: var(--z-text-sm);
    font-weight: 500;
    color: var(--z-text-muted);
    transition: background var(--z-duration-fast) var(--z-ease-out),
                color var(--z-duration-fast) var(--z-ease-out);
    text-align: left;
  }

  .cat-btn:hover {
    background: var(--z-surface-raised);
    color: var(--z-text);
  }

  .cat-btn.active {
    background: var(--z-accent);
    color: var(--z-accent-fg);
    font-weight: 600;
  }

  .settings-content {
    flex: 1;
    height: 100vh;
    overflow-y: auto;
    padding: var(--z-space-6) var(--z-space-8);
  }

  .settings-sections {
    display: flex;
    flex-direction: column;
    gap: var(--z-space-6);
    max-width: 820px;
    padding-bottom: 60px;
  }

  /* Shared subview styles scoped under .settings-content */
  .settings-content :global(.settings-card) {
    background: var(--z-surface);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-lg);
    padding: var(--z-space-5) var(--z-space-6);
    display: flex;
    flex-direction: column;
    gap: var(--z-space-5);
  }

  .settings-content :global(.card-header) {
    display: flex;
    align-items: center;
    gap: var(--z-space-3);
    border-bottom: 1px solid var(--z-border);
    padding-bottom: var(--z-space-4);
  }

  .settings-content :global(.icon-wrap) {
    width: 36px;
    height: 36px;
    border-radius: var(--z-radius-md);
    background: var(--z-surface-raised);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--z-accent);
    flex-shrink: 0;
  }

  .settings-content :global(.card-title) {
    font-size: var(--z-text-base);
    font-weight: 600;
    color: var(--z-text);
    margin-bottom: 2px;
  }

  .settings-content :global(.card-subtitle) {
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
  }

  .settings-content :global(.field-block) {
    display: flex;
    flex-direction: column;
    gap: var(--z-space-2);
  }

  .settings-content :global(.field-label) {
    font-size: var(--z-text-xs);
    font-weight: 600;
    color: var(--z-text-muted);
    text-transform: uppercase;
    letter-spacing: 0.5px;
  }

  .settings-content :global(.palette-grid) {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(136px, 1fr));
    gap: 8px;
  }

  .settings-content :global(.palette-btn) {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-md);
    cursor: pointer;
    transition: all 0.15s ease;
    text-align: left;
  }

  .settings-content :global(.palette-btn:hover) {
    border-color: var(--z-border-hover);
  }

  .settings-content :global(.palette-btn.active) {
    border-color: var(--z-accent);
    background: var(--z-accent-muted);
  }

  .settings-content :global(.color-dot) {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 1px solid var(--z-border-hover);
    flex-shrink: 0;
  }

  .settings-content :global(.color-label) {
    font-size: var(--z-text-xs);
    font-weight: 500;
    color: var(--z-text);
    flex: 1;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .settings-content :global(.check-icon) {
    color: var(--z-accent);
    flex-shrink: 0;
  }

  /* Miniature full-UI theme previews */
  .settings-content :global(.theme-mode-grid) {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    gap: 12px;
  }

  .settings-content :global(.theme-card) {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
    padding: 10px;
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-md);
    cursor: pointer;
    text-align: left;
    transition: border-color 0.15s ease, box-shadow 0.15s ease;
  }

  .settings-content :global(.theme-card:hover) {
    border-color: var(--z-border-hover);
  }

  .settings-content :global(.theme-card.selected) {
    border-color: var(--z-accent);
    box-shadow: 0 0 0 1px var(--z-accent);
  }

  .settings-content :global(.mini-ui) {
    height: 68px;
    border-radius: 7px;
    border: 1px solid rgba(128, 128, 128, 0.22);
    overflow: hidden;
    display: flex;
  }

  .settings-content :global(.mini-half) {
    flex: 1;
    display: flex;
    overflow: hidden;
  }

  .settings-content :global(.mini-rail) {
    width: 18px;
    padding: 8px 4px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 5px;
    border-right: 1px solid rgba(128, 128, 128, 0.16);
  }

  .settings-content :global(.mini-dot) {
    width: 6px;
    height: 6px;
    border-radius: 50%;
  }

  .settings-content :global(.mini-body) {
    flex: 1;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .settings-content :global(.mini-top) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .settings-content :global(.mini-bar) {
    height: 5px;
    width: 48%;
    border-radius: 99px;
  }

  .settings-content :global(.mini-pill) {
    height: 7px;
    width: 24px;
    border-radius: 99px;
  }

  .settings-content :global(.mini-cards) {
    flex: 1;
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 5px;
  }

  .settings-content :global(.mini-half .mini-cards) {
    grid-template-columns: repeat(2, 1fr);
  }

  .settings-content :global(.mini-cards span) {
    border-radius: 4px;
    border: 1px solid rgba(128, 128, 128, 0.14);
  }

  .settings-content :global(.theme-info) {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .settings-content :global(.theme-row) {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .settings-content :global(.theme-name) {
    font-size: var(--z-text-xs);
    font-weight: 600;
    color: var(--z-text);
  }

  .settings-content :global(.active-badge) {
    font-size: 9px;
    font-weight: 700;
    background: var(--z-accent);
    color: var(--z-accent-fg);
    padding: 1px 6px;
    border-radius: 9999px;
  }

  .settings-content :global(.theme-desc) {
    font-size: 11px;
    color: var(--z-text-muted);
    line-height: 1.35;
  }

  .settings-content :global(.segmented-bar) {
    display: flex;
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-md);
    padding: 3px;
    gap: 3px;
  }

  .settings-content :global(.seg-btn) {
    flex: 1;
    padding: 8px 12px;
    border-radius: var(--z-radius-sm);
    font-size: var(--z-text-xs);
    font-weight: 500;
    color: var(--z-text-muted);
    transition: all 0.15s ease;
  }

  .settings-content :global(.seg-btn:hover) {
    color: var(--z-text);
  }

  .settings-content :global(.seg-btn.active) {
    background: var(--z-accent);
    color: var(--z-accent-fg);
    font-weight: 600;
  }

  .settings-content :global(.slider-field) {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-md);
  }

  .settings-content :global(.slider-meta) {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  .settings-content :global(.slider-title) {
    font-size: var(--z-text-sm);
    font-weight: 600;
    color: var(--z-text);
    display: block;
  }

  .settings-content :global(.slider-desc) {
    font-size: 11px;
    color: var(--z-text-muted);
    display: block;
  }

  .settings-content :global(.num-pill) {
    font-size: 11px;
    font-weight: 600;
    color: var(--z-text);
    background: var(--z-border);
    padding: 2px 8px;
    border-radius: 9999px;
  }

  .settings-content :global(.slider-bar) {
    position: relative;
    height: 6px;
    background: var(--z-border);
    border-radius: 9999px;
    cursor: pointer;
    margin: 6px 0;
  }

  .settings-content :global(.slider-fill) {
    position: absolute;
    height: 100%;
    background: var(--z-accent);
    border-radius: 9999px;
  }

  .settings-content :global(.slider-handle) {
    position: absolute;
    top: 50%;
    transform: translate(-50%, -50%);
    width: 14px;
    height: 14px;
    background: var(--z-surface);
    border: 2px solid var(--z-accent);
    border-radius: 50%;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.4);
    cursor: grab;
  }

  .settings-content :global(.setting-toggle-row),
  .settings-content :global(.setting-action-row) {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 10px 0;
    border-top: 1px solid var(--z-border);
    gap: var(--z-space-4);
  }

  .settings-content :global(.toggle-title) {
    font-size: var(--z-text-sm);
    font-weight: 500;
    color: var(--z-text);
    display: block;
  }

  .settings-content :global(.toggle-desc) {
    font-size: 11px;
    color: var(--z-text-muted);
    display: block;
  }

  .settings-content :global(.switch-control) {
    width: 38px;
    height: 22px;
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    border-radius: 9999px;
    position: relative;
    transition: all 0.2s ease;
    flex-shrink: 0;
  }

  .settings-content :global(.switch-control.checked) {
    background: var(--z-accent);
    border-color: var(--z-accent);
  }

  .settings-content :global(.switch-dot) {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 16px;
    height: 16px;
    background: var(--z-text-muted);
    border-radius: 50%;
    transition: transform 0.2s ease;
  }

  .settings-content :global(.switch-control.checked .switch-dot) {
    background: var(--z-accent-fg);
    transform: translateX(16px);
  }

  .settings-content :global(.clear-btn) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 8px 14px;
    background: rgba(239, 68, 68, 0.12);
    border: 1px solid rgba(239, 68, 68, 0.25);
    color: #ef4444;
    font-size: var(--z-text-xs);
    font-weight: 600;
    border-radius: var(--z-radius-md);
  }

  .settings-content :global(.clear-btn:hover) {
    background: rgba(239, 68, 68, 0.22);
  }

  .settings-content :global(.row-actions) {
    display: flex;
    gap: 8px;
    flex-shrink: 0;
  }

  .settings-content :global(.action-secondary-btn) {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 8px 14px;
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    color: var(--z-text);
    font-size: var(--z-text-xs);
    font-weight: 600;
    border-radius: var(--z-radius-md);
  }

  .settings-content :global(.action-secondary-btn:hover) {
    border-color: var(--z-accent);
  }

  .settings-content :global(.hidden-file-input) {
    display: none;
  }

  .settings-content :global(.server-grid) {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 12px;
  }

  .settings-content :global(.text-input) {
    width: 100%;
    padding: 9px 12px;
    border-radius: var(--z-radius-md);
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    color: var(--z-text);
    font-size: var(--z-text-sm);
  }

  .settings-content :global(.text-input:focus) {
    border-color: var(--z-accent);
  }

  .settings-content :global(.domains-textarea) {
    resize: vertical;
    min-height: 92px;
    font-family: var(--z-font-mono);
    line-height: 1.5;
  }

  .settings-content :global(.about-shortcut-card) {
    border-color: var(--z-border-hover);
  }

  .settings-content :global(.about-card-content) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--z-space-4);
    flex-wrap: wrap;
  }

  .settings-content :global(.about-brand-group) {
    display: flex;
    align-items: center;
    gap: var(--z-space-4);
  }

  .settings-content :global(.settings-logo-img) {
    width: 44px;
    height: 44px;
    object-fit: contain;
    filter: drop-shadow(0 0 10px var(--z-accent-glow));
  }

  .settings-content :global(.about-action-btn) {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 10px 20px;
    background: var(--z-accent);
    color: var(--z-accent-fg);
    font-size: var(--z-text-sm);
    font-weight: 600;
    border-radius: var(--z-radius-md);
    box-shadow: 0 4px 16px var(--z-accent-glow);
  }

  @media (max-width: 720px) {
    .settings-shell {
      flex-direction: column;
    }
    .settings-sidebar {
      width: 100%;
      height: auto;
      border-right: none;
      border-bottom: 1px solid var(--z-border);
      padding: var(--z-space-3);
    }
    .cat-list {
      flex-direction: row;
      overflow-x: auto;
    }
    .cat-btn {
      white-space: nowrap;
    }
    .settings-content {
      height: auto;
      padding: var(--z-space-4);
    }
  }
</style>
