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

  $: stepIndex =
    cfState === 'solved' ? 3 :
    cfState === 'verifying' ? 2 :
    cfState === 'opening' ? 1 : 0;
</script>

<div class="cf-gate" class:modal-panel={modal}>
  {#if modal && onClose}
    <button type="button" class="cf-close-btn" on:click={onClose} title="Close">
      <X size={18} />
    </button>
  {/if}

  <div class="cf-badge-ring" class:is-solved={cfState === 'solved'} class:is-failed={cfState === 'failed' || cfState === 'cancelled'}>
    {#if cfState === 'opening' || cfState === 'verifying'}
      <Loader2 size={36} class="cf-spin" />
    {:else if cfState === 'solved'}
      <CheckCircle2 size={36} />
    {:else if cfState === 'failed' || cfState === 'cancelled'}
      <AlertTriangle size={36} />
    {:else}
      <ShieldAlert size={36} />
    {/if}
  </div>

  <h2 class="cf-title">
    {#if cfState === 'solved'}
      Verification Complete
    {:else if cfState === 'verifying'}
      Syncing Session Cookies...
    {:else if cfState === 'opening'}
      Waiting for Z Browser Check
    {:else if cfState === 'failed'}
      Verification Incomplete
    {:else if cfState === 'cancelled'}
      Verification Cancelled
    {:else}
      Cloudflare Verification Required
    {/if}
  </h2>

  <p class="cf-desc">
    {#if statusMessage}
      {statusMessage}
    {:else}
      <strong>{sourceName}</strong> is protected by a Cloudflare challenge. Complete the check once in Z Browser to sync your session cookies.
    {/if}
  </p>

  {#if errorMessage && cfState === 'idle'}
    <p class="cf-err-hint">{errorMessage}</p>
  {/if}

  <div class="cf-steps" aria-label="Verification progress">
    <div class="cf-step" class:done={stepIndex >= 1}>
      <span class="step-dot">1</span>
      <span>Open Z Browser</span>
    </div>
    <div class="cf-step-line" class:done={stepIndex >= 2}></div>
    <div class="cf-step" class:done={stepIndex >= 2}>
      <span class="step-dot">2</span>
      <span>Verify Check</span>
    </div>
    <div class="cf-step-line" class:done={stepIndex >= 3}></div>
    <div class="cf-step" class:done={stepIndex >= 3}>
      <span class="step-dot">3</span>
      <span>Sync & Load</span>
    </div>
  </div>

  <div class="cf-actions">
    <button
      type="button"
      class="cf-btn primary"
      on:click={startVerification}
      disabled={cfState === 'opening' || cfState === 'verifying'}
    >
      <ShieldAlert size={16} />
      <span>{cfState === 'opening' || cfState === 'verifying' ? 'Verifying...' : 'Pass Cloudflare (Z Browser)'}</span>
    </button>

    {#if onRetry}
      <button type="button" class="cf-btn secondary" on:click={onRetry}>
        <RefreshCw size={15} />
        <span>Retry</span>
      </button>
    {/if}
  </div>

  {#if attemptCount >= 2 && cfState !== 'solved'}
    <p class="cf-loop-note">
      If this site uses strict TLS/Turnstile binding that rejects automated replay, paste your browser <code>cf_clearance</code> cookie below.
    </p>
  {/if}

  <button type="button" class="cf-manual-toggle" on:click={() => (showManual = !showManual)}>
    <KeyRound size={13} />
    <span>{showManual ? 'Hide Manual Cookie Fallback' : 'Manual Cookie Fallback'}</span>
  </button>

  {#if showManual}
    <div class="cf-manual-box">
      <textarea
        bind:value={cookieInput}
        rows="3"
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
    max-width: 520px;
    width: 100%;
    margin: var(--z-space-8) auto;
    padding: var(--z-space-6);
    background: var(--z-surface);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-xl);
    box-shadow: var(--z-shadow-card);
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: var(--z-space-3);
  }

  .cf-gate.modal-panel {
    margin: 0;
    background: var(--z-surface);
    border-color: var(--z-border-hover);
  }

  .cf-close-btn {
    position: absolute;
    top: var(--z-space-3);
    right: var(--z-space-3);
    width: 32px;
    height: 32px;
    border-radius: var(--z-radius-full);
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--z-text-muted);
    background: var(--z-surface-raised);
  }

  .cf-close-btn:hover {
    color: var(--z-text);
    background: var(--z-surface-hover);
  }

  .cf-badge-ring {
    width: 68px;
    height: 68px;
    border-radius: var(--z-radius-full);
    background: var(--z-accent-muted);
    color: var(--z-accent);
    display: flex;
    align-items: center;
    justify-content: center;
    border: 1px solid var(--z-border-hover);
  }

  .cf-badge-ring.is-solved {
    background: rgba(34, 197, 94, 0.16);
    color: #22c55e;
  }

  .cf-badge-ring.is-failed {
    background: rgba(245, 158, 11, 0.16);
    color: #f59e0b;
  }

  :global(.cf-spin) {
    animation: cfSpin 1s linear infinite;
  }

  @keyframes cfSpin {
    to { transform: rotate(360deg); }
  }

  .cf-title {
    margin: 0;
    font-size: var(--z-text-xl);
    font-weight: 700;
    color: var(--z-text);
  }

  .cf-desc {
    margin: 0;
    font-size: var(--z-text-sm);
    color: var(--z-text-muted);
    line-height: 1.5;
    max-width: 44ch;
  }

  .cf-err-hint {
    margin: 0;
    padding: 6px 10px;
    border-radius: var(--z-radius-sm);
    background: var(--z-surface-raised);
    color: var(--z-text-muted);
    font-size: var(--z-text-xs);
    font-family: var(--z-font-mono);
    word-break: break-word;
    max-width: 100%;
  }

  .cf-steps {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: var(--z-space-1) 0;
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
  }

  .cf-step {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .cf-step.done {
    color: var(--z-text);
    font-weight: 600;
  }

  .step-dot {
    width: 20px;
    height: 20px;
    border-radius: var(--z-radius-full);
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 11px;
  }

  .cf-step.done .step-dot {
    background: var(--z-accent);
    border-color: var(--z-accent);
    color: var(--z-accent-fg, #fff);
  }

  .cf-step-line {
    width: 22px;
    height: 2px;
    background: var(--z-border);
  }

  .cf-step-line.done {
    background: var(--z-accent);
  }

  .cf-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--z-space-2);
    margin-top: var(--z-space-1);
  }

  .cf-btn {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 10px 16px;
    border-radius: var(--z-radius-md);
    font-size: var(--z-text-sm);
    font-weight: 600;
    cursor: pointer;
    transition: transform var(--z-duration-fast) var(--z-ease-out), opacity var(--z-duration-fast);
  }

  .cf-btn:disabled {
    opacity: 0.65;
    cursor: wait;
  }

  .cf-btn.primary {
    background: var(--z-accent);
    color: var(--z-accent-fg, #fff);
  }

  .cf-btn.secondary {
    background: var(--z-surface-raised);
    color: var(--z-text);
    border: 1px solid var(--z-border);
  }

  .cf-btn.small {
    padding: 6px 12px;
    font-size: var(--z-text-xs);
  }

  .cf-loop-note {
    margin: 0;
    font-size: var(--z-text-xs);
    color: #f59e0b;
    max-width: 46ch;
  }

  .cf-manual-toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
    background: transparent;
    cursor: pointer;
  }

  .cf-manual-toggle:hover {
    color: var(--z-text);
  }

  .cf-manual-box {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .cf-cookie-input {
    width: 100%;
    padding: 10px;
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
