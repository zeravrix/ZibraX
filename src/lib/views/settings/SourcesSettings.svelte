<script>
  import { ShieldCheck, Server, Globe, Check } from 'lucide-svelte';

  let {
    currentSettings,
    customDomainsText = $bindable(''),
    onToggle,
    onSaveServers,
    onSaveDomains,
  } = $props();
</script>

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

  <div class="setting-toggle-row">
    <div>
      <span class="toggle-title">DNS-over-HTTPS (DoH)</span>
      <span class="toggle-desc">Bypass local DNS blocking and protect scraping requests</span>
    </div>
    <button
      type="button"
      class="switch-control"
      class:checked={currentSettings.dns_over_https}
      aria-label="DNS-over-HTTPS"
      onclick={() => onToggle('dns_over_https')}
    >
      <div class="switch-dot"></div>
    </button>
  </div>
</section>

<section class="settings-card">
  <div class="card-header">
    <div class="icon-wrap"><Server size={18} /></div>
    <div>
      <h2 class="card-title">Self-Hosted Servers</h2>
      <p class="card-subtitle">Configure Komga or Kavita instances and optional API keys.</p>
    </div>
  </div>

  <div class="server-grid">
    <div class="field-block">
      <label for="komga-url" class="field-label">Komga Server URL</label>
      <input id="komga-url" type="url" class="text-input" bind:value={currentSettings.komga_server_url} placeholder="http://localhost:25600" />
    </div>
    <div class="field-block">
      <label for="komga-key" class="field-label">Komga API Key</label>
      <input id="komga-key" type="password" class="text-input" bind:value={currentSettings.komga_api_key} placeholder="Optional X-API-Key" />
    </div>
    <div class="field-block">
      <label for="kavita-url" class="field-label">Kavita Server URL</label>
      <input id="kavita-url" type="url" class="text-input" bind:value={currentSettings.kavita_server_url} placeholder="http://localhost:5000" />
    </div>
    <div class="field-block">
      <label for="kavita-key" class="field-label">Kavita API Key / Token</label>
      <input id="kavita-key" type="password" class="text-input" bind:value={currentSettings.kavita_api_key} placeholder="Optional API key" />
    </div>
  </div>

  <div class="setting-action-row">
    <span class="toggle-desc">Applied immediately to Komga and Kavita sources upon saving.</span>
    <button type="button" class="about-action-btn" onclick={onSaveServers}>
      <Check size={14} />
      <span>Save Servers</span>
    </button>
  </div>
</section>

<section class="settings-card">
  <div class="card-header">
    <div class="icon-wrap"><Globe size={18} /></div>
    <div>
      <h2 class="card-title">Custom Source Domains</h2>
      <p class="card-subtitle">Override source mirror URLs immediately without waiting for an update.</p>
    </div>
  </div>

  <div class="field-block">
    <label class="field-label" for="custom-domains">Overrides (one per line: SOURCE_ID=https://new-domain.com)</label>
    <textarea
      id="custom-domains"
      class="text-input domains-textarea"
      rows="4"
      bind:value={customDomainsText}
      placeholder="ASURASCANS=https://asuracomic.net&#10;zibra:kiryuu=kiryuu.io"
    ></textarea>
  </div>

  <div class="setting-action-row">
    <span class="toggle-desc">Applied immediately to builtin and catalog sources upon saving.</span>
    <button type="button" class="about-action-btn" onclick={onSaveDomains}>
      <Check size={14} />
      <span>Save Domains</span>
    </button>
  </div>
</section>
