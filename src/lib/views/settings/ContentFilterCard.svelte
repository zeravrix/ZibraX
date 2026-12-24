<script>
  import { ShieldCheck } from 'lucide-svelte';
  import { appState } from '../../stores/app.svelte.js';

  let { currentSettings, onToggle } = $props();
</script>

{#if !appState.sfwOnly}
<section class="settings-card">
  <div class="card-header">
    <div class="icon-wrap"><ShieldCheck size={18} /></div>
    <div>
      <h2 class="card-title">Content & Privacy</h2>
      <p class="card-subtitle">Source filtering and network privacy toggles.</p>
    </div>
  </div>

  <div class="setting-toggle-row">
    <div>
      <span class="toggle-title">Include 18+ Mature Content</span>
      <span class="toggle-desc">Show adult sources and titles in search</span>
    </div>
    <button
      type="button"
      class="switch-control"
      class:checked={currentSettings.nsfw_enabled}
      aria-label="Include 18+ Mature Content"
      onclick={() => onToggle('nsfw_enabled')}
    >
      <div class="switch-dot"></div>
    </button>
  </div>
</section>
{/if}
