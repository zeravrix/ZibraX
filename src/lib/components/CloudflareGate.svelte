<script>
  import { onMount, onDestroy } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { notify } from '../stores/app.svelte.js';
  import { ShieldAlert, RefreshCw, CheckCircle2, AlertTriangle, KeyRound, X, Loader2 } from 'lucide-svelte';

  export let sourceId = '';
  export let sourceName = 'Source';
  export let targetUrl = '';
  export let errorMessage = '';
  export let modal = false;
  export let onSolved = null;
  export let onRetry = null;
  export let onClose = null;

  let cfState = 'idle'; // 'idle' | 'opening' | 'verifying' | 'solved' | 'failed' | 'cancelled'
  let statusMessage = '';
  let showManual = false;
  let cookieInput = '';
  let attemptCount = 0;
  let unlistenStatus = null;

  $: if (sourceId) {
    loadSavedCookie();
  }

  async function loadSavedCookie() {
    if (!sourceId) return;
    try {
      cookieInput = await invoke('get_source_cookies', { sourceId });
    } catch (_) {}
  }

  async function startVerification() {
    if (!sourceId || cfState === 'opening' || cfState === 'verifying') return;
    attemptCount += 1;
    cfState = 'opening';
    statusMessage = `Opening Z Browser for ${sourceName}...`;
    try {
      await invoke('open_cloudflare_solver', {
        url: targetUrl || 'https://google.com',
        title: `${sourceName} — Z Browser Verification`,
        sourceId,
      });
    } catch (e) {
      cfState = 'failed';
      statusMessage = String(e);
      notify('Solver error: ' + e);
    }
  }

  async function saveManualCookies() {
    if (!sourceId) return;
    try {
      const saved = await invoke('save_source_cookies', {
        sourceId,
        cookie: cookieInput,
        baseUrl: targetUrl || null,
      });
      cookieInput = saved || '';
      cfState = 'solved';
      statusMessage = saved ? 'Cookies saved. Retrying source...' : 'Saved empty cookie state.';
      notify(saved ? 'Session cookies saved' : 'Updated cookies');
      onSolved?.();
    } catch (e) {
      cfState = 'failed';
      statusMessage = String(e);
      notify('Error saving cookies: ' + e);
    }
  }

  async function clearCookies() {
    if (!sourceId) return;
    try {
      await invoke('clear_source_cookies', { sourceId });
      cookieInput = '';
      cfState = 'idle';
      statusMessage = 'Cleared saved cookies for this source.';
      notify('Cleared source cookies');
    } catch (e) {
      notify('Error clearing cookies: ' + e);
    }
  }

  onMount(async () => {
    await loadSavedCookie();
    try {
      unlistenStatus = await listen('cloudflare-status', (event) => {
        const payload = event.payload;
        if (!payload || payload.source_id !== sourceId) return;
        cfState = payload.status || 'idle';
        statusMessage = payload.message || '';
        if (cfState === 'solved') {
          if (payload.cookies) cookieInput = payload.cookies;
          onSolved?.();
        } else if (cfState === 'failed' || cfState === 'cancelled') {
          showManual = attemptCount >= 2 || cfState === 'failed';
        }
      });
    } catch (e) {
      console.warn('Could not listen to cloudflare-status:', e);
    }
  });

  onDestroy(() => {
    if (unlistenStatus) unlistenStatus();
  });

  $: statusTitle =
    cfState === 'solved' ? 'Session verified' :
    cfState === 'verifying' ? 'Syncing session cookies...' :
    cfState === 'opening' ? 'Complete the check in Z Browser' :
    cfState === 'failed' ? 'Verification incomplete' :
    cfState === 'cancelled' ? 'Verification cancelled' :
    'Source verification required';
</script>

<div class="cf-gate" class:modal-panel={modal}>
  {#if modal && onClose}
    <button type="button" class="cf-close-btn" on:click={onClose} title="Close">
      <X size={16} />
    </button>
  {/if}

  <div class="cf-head">
    <span class="cf-icon" class:is-solved={cfState === 'solved'} class:is-failed={cfState === 'failed' || cfState === 'cancelled'}>
      {#if cfState === 'opening' || cfState === 'verifying'}
        <Loader2 size={18} class="cf-spin" />
      {:else if cfState === 'solved'}
        <CheckCircle2 size={18} />
      {:else if cfState === 'failed' || cfState === 'cancelled'}
        <AlertTriangle size={18} />
      {:else}
        <ShieldAlert size={18} />
      {/if}
    </span>
    <div class="cf-head-text">
      <h2 class="cf-title">{statusTitle}</h2>
      <p class="cf-desc">
        {statusMessage || `${sourceName} blocked direct requests. Pass the check once in Z Browser to sync cookies.`}
      </p>
    </div>
  </div>

  {#if errorMessage && cfState === 'idle'}
    <p class="cf-err-hint">{errorMessage}</p>
  {/if}

  <div class="cf-actions">
    <button
      type="button"
      class="cf-btn primary"
      on:click={startVerification}
      disabled={cfState === 'opening' || cfState === 'verifying'}
    >
      <ShieldAlert size={15} />
      <span>{cfState === 'opening' || cfState === 'verifying' ? 'Waiting for browser...' : 'Verify in Z Browser'}</span>
    </button>

    {#if onRetry}
      <button type="button" class="cf-btn secondary" on:click={onRetry}>
        <RefreshCw size={14} />
        <span>Retry</span>
      </button>
    {/if}

    <button type="button" class="cf-manual-toggle" on:click={() => (showManual = !showManual)}>
      <KeyRound size={13} />
      <span>{showManual ? 'Hide Cookie Input' : 'Paste Cookie'}</span>
    </button>
  </div>

  {#if attemptCount >= 2 && cfState !== 'solved'}
    <p class="cf-loop-note">
      Strict Turnstile checks can bind to browser TLS. Open the site in your browser and paste its <code>cf_clearance</code> cookie if loops persist.
    </p>
  {/if}

  {#if showManual}
    <div class="cf-manual-box">
      <textarea
        bind:value={cookieInput}
        rows="2"
        placeholder="cf_clearance=...; __cf_bm=..."
        class="cf-cookie-input"
      ></textarea>
      <div class="cf-manual-actions">
        <button type="button" class="cf-btn secondary small" on:click={clearCookies}>Clear</button>
        <button type="button" class="cf-btn primary small" on:click={saveManualCookies}>Save & Retry</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .cf-gate {
    position: relative;
    max-width: 460px;
    width: 100%;
    margin: var(--z-space-6) auto;
    padding: var(--z-space-5);
    background: var(--z-surface);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-lg);
    box-shadow: var(--z-shadow-card);
    display: flex;
    flex-direction: column;
    gap: var(--z-space-3);
  }

  .cf-gate.modal-panel {
    margin: 0;
    border-color: var(--z-border-hover);
  }

  .cf-close-btn {
    position: absolute;
    top: 12px;
    right: 12px;
    width: 28px;
    height: 28px;
    border-radius: var(--z-radius-sm);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--z-text-muted);
    background: transparent;
  }

  .cf-close-btn:hover {
    color: var(--z-text);
    background: var(--z-surface-raised);
  }

  .cf-head {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    padding-right: 28px;
  }

  .cf-icon {
    width: 34px;
    height: 34px;
    border-radius: var(--z-radius-md);
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    color: var(--z-text);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .cf-icon.is-solved {
    color: #22c55e;
    border-color: rgba(34, 197, 94, 0.35);
  }

  .cf-icon.is-failed {
    color: #f59e0b;
    border-color: rgba(245, 158, 11, 0.35);
  }

  .cf-head-text {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  :global(.cf-spin) {
    animation: cfSpin 1s linear infinite;
  }

  @keyframes cfSpin {
    to { transform: rotate(360deg); }
  }

  .cf-title {
    margin: 0;
    font-size: var(--z-text-base);
    font-weight: 700;
    color: var(--z-text);
  }

  .cf-desc {
    margin: 0;
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
    line-height: 1.5;
  }

  .cf-err-hint {
    margin: 0;
    padding: 6px 10px;
    border-radius: var(--z-radius-sm);
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    color: var(--z-text-muted);
    font-size: var(--z-text-xs);
    font-family: var(--z-font-mono);
    word-break: break-word;
  }

  .cf-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--z-space-2);
  }

  .cf-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 8px 14px;
    border-radius: var(--z-radius-md);
    font-size: var(--z-text-xs);
    font-weight: 600;
    cursor: pointer;
    transition: opacity var(--z-duration-fast);
  }

  .cf-btn:disabled {
    opacity: 0.65;
    cursor: wait;
  }

  .cf-btn.primary {
    background: var(--z-accent);
    color: var(--z-accent-fg, #ffffff);
  }

  .cf-btn.secondary {
    background: var(--z-surface-raised);
    color: var(--z-text);
    border: 1px solid var(--z-border);
  }

  .cf-btn.small {
    padding: 6px 12px;
  }

  .cf-loop-note {
    margin: 0;
    font-size: var(--z-text-xs);
    color: #f59e0b;
    line-height: 1.4;
  }

  .cf-manual-toggle {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-left: auto;
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
    background: transparent;
    cursor: pointer;
  }

  .cf-manual-toggle:hover {
    color: var(--z-text);
  }

  .cf-manual-box {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .cf-cookie-input {
    width: 100%;
    padding: 8px 10px;
    border-radius: var(--z-radius-md);
    background: var(--z-bg);
    color: var(--z-text);
    border: 1px solid var(--z-border);
    font-family: var(--z-font-mono);
    font-size: var(--z-text-xs);
    resize: vertical;
  }

  .cf-manual-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
