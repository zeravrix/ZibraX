<script>
  import { appState, applyTheme, updateSettings, plainSnapshot } from '../stores/app.svelte.js';
  import { THEME_OPTIONS } from '../utils/theme.js';
  import { Check, ArrowRight } from 'lucide-svelte';

  let { onComplete } = $props();

  let draft = $state(plainSnapshot(appState.settings || {}));
  let saving = $state(false);

  const languages = [
    { id: 'ALL', label: 'All Languages' },
    { id: 'en', label: 'English' },
    { id: 'ar', label: 'Arabic' },
    { id: 'fr', label: 'French' },
  ];

  const readerModes = [
    { id: 'Vertical', label: 'Webtoon' },
    { id: 'Single', label: 'Single Page' },
    { id: 'Double', label: 'Double Spread' },
    { id: 'Auto', label: 'Auto' },
  ];

  const cachePresets = [512, 1024, 2048, 4096];

  function selectTheme(id) {
    draft.theme = id;
    applyTheme(draft);
  }

  async function finish() {
    if (saving) return;
    saving = true;
    draft.onboarding_completed = true;
    const ok = await updateSettings(draft);
    saving = false;
    if (ok) onComplete?.();
  }
</script>

<div class="onboarding-backdrop" role="dialog" aria-modal="true" aria-label="Welcome to ZibraX">
  <div class="onboarding-card">
    <div class="ob-header">
      <img src="/logo.png" alt="ZibraX" class="ob-logo" />
      <div>
        <h1 class="ob-title">Welcome to ZibraX</h1>
        <p class="ob-sub">Pick your defaults. You can change these anytime in Settings.</p>
      </div>
    </div>

    <div class="ob-section">
      <span class="ob-label">Theme</span>
      <div class="ob-grid-4">
        {#each THEME_OPTIONS as opt (opt.id)}
          <button
            type="button"
            class="ob-pill"
            class:active={String(draft.theme || 'Dark').toLowerCase() === opt.id.toLowerCase()}
            onclick={() => selectTheme(opt.id)}
          >
            <span>{opt.label}</span>
          </button>
        {/each}
      </div>
    </div>

    <div class="ob-section">
      <span class="ob-label">Preferred Source Language</span>
      <div class="ob-grid-4">
        {#each languages as lang (lang.id)}
          <button
            type="button"
            class="ob-pill"
            class:active={(draft.preferred_source_language || 'ALL') === lang.id}
            onclick={() => (draft.preferred_source_language = lang.id)}
          >
            <span>{lang.label}</span>
          </button>
        {/each}
      </div>
    </div>

    <div class="ob-section">
      <span class="ob-label">Default Reading Mode</span>
      <div class="ob-grid-4">
        {#each readerModes as mode (mode.id)}
          <button
            type="button"
            class="ob-pill"
            class:active={(draft.reader_mode || 'Vertical') === mode.id}
            onclick={() => (draft.reader_mode = mode.id)}
          >
            <span>{mode.label}</span>
          </button>
        {/each}
      </div>
    </div>

    <div class="ob-section">
      <span class="ob-label">Maximum Cache Size</span>
      <div class="ob-grid-4">
        {#each cachePresets as mb (mb)}
          <button
            type="button"
            class="ob-pill"
            class:active={Number(draft.max_cache_size_mb ?? 1024) === mb}
            onclick={() => (draft.max_cache_size_mb = mb)}
          >
            <Check size={13} class={Number(draft.max_cache_size_mb ?? 1024) === mb ? 'ob-check' : 'ob-check-hidden'} />
            <span>{mb >= 1024 ? `${mb / 1024} GB` : `${mb} MB`}</span>
          </button>
        {/each}
      </div>
    </div>

    <button type="button" class="ob-submit" disabled={saving} onclick={finish}>
      <span>{saving ? 'Saving...' : 'Get Started'}</span>
      <ArrowRight size={16} />
    </button>
  </div>
</div>

<style>
  .onboarding-backdrop {
    position: fixed;
    inset: 0;
    z-index: 500;
    background: var(--z-bg);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--z-space-5);
  }

  .onboarding-card {
    width: min(600px, 96vw);
    background: var(--z-surface);
    border: 1px solid var(--z-border-hover);
    border-radius: var(--z-radius-xl);
    padding: var(--z-space-6);
    display: flex;
    flex-direction: column;
    gap: var(--z-space-5);
    box-shadow: var(--z-shadow-card);
  }

  .ob-header {
    display: flex;
    align-items: center;
    gap: var(--z-space-4);
  }

  .ob-logo {
    width: 48px;
    height: 48px;
    object-fit: contain;
  }

  .ob-title {
    font-size: var(--z-text-xl);
    font-weight: 700;
    color: var(--z-text);
  }

  .ob-sub {
    font-size: var(--z-text-sm);
    color: var(--z-text-muted);
  }

  .ob-section {
    display: flex;
    flex-direction: column;
    gap: var(--z-space-2);
  }

  .ob-label {
    font-size: var(--z-text-xs);
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.5px;
    color: var(--z-text-muted);
  }

  .ob-grid-4 {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(115px, 1fr));
    gap: 8px;
  }

  .ob-pill {
    padding: 10px 12px;
    border-radius: var(--z-radius-md);
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    color: var(--z-text);
    font-size: var(--z-text-xs);
    font-weight: 600;
    gap: 6px;
    transition: border-color 0.15s ease, background 0.15s ease;
  }

  .ob-pill:hover {
    border-color: var(--z-border-hover);
  }

  .ob-pill.active {
    background: var(--z-accent);
    border-color: var(--z-accent);
    color: var(--z-accent-fg);
  }

  :global(.ob-check) {
    display: inline-flex;
  }

  :global(.ob-check-hidden) {
    display: none;
  }

  .ob-submit {
    align-self: flex-end;
    padding: 11px 24px;
    border-radius: var(--z-radius-md);
    background: var(--z-accent);
    color: var(--z-accent-fg);
    font-size: var(--z-text-sm);
    font-weight: 700;
    gap: 8px;
  }

  .ob-submit:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }
</style>
