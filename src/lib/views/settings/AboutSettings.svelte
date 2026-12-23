<script>
  import { Info } from 'lucide-svelte';
  import { navigate } from '../../stores/app.svelte.js';
</script>

<section class="settings-card about-shortcut-card">
  <div class="about-card-content">
    <div class="about-brand-group">
      <img src="/logo.png" alt="ZibraX" class="settings-logo-img" />
      <div>
        <h2 class="card-title">ZibraX Desktop</h2>
        <p class="card-subtitle">v2.3.1 • Rust Engine & Svelte 5</p>
      </div>
    </div>
    <button type="button" class="about-action-btn" onclick={() => navigate('about')}>
      <Info size={16} />
      <span>About & Links</span>
    </button>
  </div>
</section>
