<script>
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { appState, notify, mediaUrl, plainSnapshot } from '../stores/app.svelte.js';
  import { Search, X, ArrowRightLeft, BookOpen, CheckCircle, Loader2 } from 'lucide-svelte';

  let {
    sourceManga,
    oldChapters = [],
    oldReadCount = 0,
    oldProgressChapterNum = null,
    onClose,
    onMigrated,
  } = $props();

  let query = $state('');
  let searching = $state(false);
  let results = $state([]);
  let searchErr = $state('');
  let searchSeq = 0;

  let selectedCandidate = $state(null);
  let previewLoading = $state(false);
  let previewDetails = $state(null);
  let previewChapters = $state([]);
  let previewErr = $state('');
  let migrating = $state(false);

  const pinnedTargetIds = $derived(
    (appState.settings?.pinned_source_ids || []).filter((id) => id !== sourceManga?.source_id)
  );

  function chapterKey(num) {
    if (num === null || num === undefined || !Number.isFinite(Number(num))) return null;
    return Math.round(Number(num) * 1000);
  }

  const matchedPreview = $derived.by(() => {
    const newNums = new Set(
      previewChapters.map((c) => chapterKey(c.number)).filter((k) => k !== null)
    );
    const oldNums = new Set(
      oldChapters.map((c) => chapterKey(c.number)).filter((k) => k !== null)
    );
    let overlap = 0;
    for (const k of oldNums) {
      if (newNums.has(k)) overlap += 1;
    }
    const progKey = chapterKey(oldProgressChapterNum);
    const progMatch = progKey !== null
      ? previewChapters.find((c) => chapterKey(c.number) === progKey) || null
      : null;
    return {
      oldCount: oldChapters.length,
      newCount: previewChapters.length,
      overlap,
      progMatch,
    };
  });

  async function runSearch() {
    const q = query.trim();
    if (!q) return;
    if (pinnedTargetIds.length === 0) {
      results = [];
      searchErr = 'Pin at least one other source in Explore to migrate.';
      return;
    }
    const seq = ++searchSeq;
    searching = true;
    searchErr = '';
    selectedCandidate = null;
    previewDetails = null;
    previewChapters = [];
    previewErr = '';
    try {
      const list = await invoke('search_global', {
        query: q,
        pinnedIds: pinnedTargetIds,
        nsfwEnabled: appState.settings?.nsfw_enabled ?? false,
      });
      if (seq !== searchSeq) return;
      results = (Array.isArray(list) ? list : []).filter((m) => m.id !== sourceManga?.id);
    } catch (e) {
      if (seq !== searchSeq) return;
      searchErr = String(e);
      results = [];
    } finally {
      if (seq === searchSeq) searching = false;
    }
  }

  async function selectCandidate(cand) {
    selectedCandidate = cand;
    previewLoading = true;
    previewDetails = null;
    previewChapters = [];
    previewErr = '';
    try {
      const [detRes, chRes] = await Promise.allSettled([
        invoke('get_manga_details', {
          sourceId: cand.source_id,
          manga: plainSnapshot(cand),
        }),
        invoke('get_chapters', {
          sourceId: cand.source_id,
          manga: plainSnapshot(cand),
        }),
      ]);
      previewDetails = detRes.status === 'fulfilled' ? detRes.value : cand;
      if (chRes.status === 'fulfilled') {
        previewChapters = Array.isArray(chRes.value)
          ? chRes.value
          : (chRes.value?.chapters || []);
      } else {
        previewErr = `Could not load chapters: ${chRes.reason}`;
      }
    } finally {
      previewLoading = false;
    }
  }

  async function confirmMigration() {
    if (!selectedCandidate || migrating) return;
    const target = previewDetails || selectedCandidate;
    migrating = true;
    try {
      const report = await invoke('migrate_manga_source', {
        oldMangaId: sourceManga.id,
        newManga: plainSnapshot(target),
        newChapters: plainSnapshot(previewChapters),
      });
      const mappedNote = report.total_old_read_chapters > 0
        ? ` (${report.mapped_read_chapters}/${report.total_old_read_chapters} read chapters mapped)`
        : '';
      notify(`Migrated to ${target.source_id}${mappedNote}`);
      onMigrated?.(target);
    } catch (e) {
      notify('Migration failed: ' + e);
    } finally {
      migrating = false;
    }
  }

  onMount(() => {
    query = sourceManga?.title || '';
    if (query.trim()) {
      runSearch();
    }
  });
</script>

<div class="migrate-modal" role="dialog" aria-modal="true" aria-label="Migrate Source">
  <header class="mm-header">
    <div class="mm-title-row">
      <ArrowRightLeft size={18} class="mm-accent" />
      <h2>Migrate Source</h2>
    </div>
    <button type="button" class="mm-close" aria-label="Close" onclick={onClose}>
      <X size={18} />
    </button>
  </header>

  <p class="mm-subtitle">
    Searching {pinnedTargetIds.length} pinned Explore {pinnedTargetIds.length === 1 ? 'source' : 'sources'}
    (excluding <strong>{sourceManga?.source_id}</strong>). Old entry stays intact unless migration succeeds.
  </p>

  <form class="mm-search" onsubmit={(e) => { e.preventDefault(); runSearch(); }}>
    <Search size={15} class="mm-search-icon" />
    <input
      type="text"
      class="mm-input"
      bind:value={query}
      placeholder="Search title across pinned sources..."
      aria-label="Search migration target"
    />
    <button type="submit" class="mm-btn" disabled={searching || !query.trim()}>
      {searching ? 'Searching...' : 'Search'}
    </button>
  </form>

  {#if searchErr}
    <div class="mm-err">{searchErr}</div>
  {/if}

  <div class="mm-body">
    <div class="mm-results">
      {#if searching}
        <div class="mm-empty"><Loader2 size={18} class="spin" /> Searching pinned sources...</div>
      {:else if results.length === 0}
        <div class="mm-empty">No matches found in pinned sources.</div>
      {:else}
        {#each results as cand (cand.id)}
          {@const ref = cand.url || (/^https?:\/\//i.test(cand.id) ? cand.id : null)}
          <button
            type="button"
            class="mm-cand"
            class:active={selectedCandidate?.id === cand.id}
            onclick={() => selectCandidate(cand)}
          >
            <div class="mm-cover">
              {#if cand.cover_url}
                <img src={mediaUrl(cand.cover_url, ref, 'cover', null, cand.id, cand.source_id)} alt="" />
              {:else}
                <BookOpen size={16} />
              {/if}
            </div>
            <div class="mm-cand-info">
              <span class="mm-cand-title">{cand.title}</span>
              <span class="mm-cand-src">{cand.source_id}</span>
            </div>
          </button>
        {/each}
      {/if}
    </div>

    <div class="mm-preview">
      {#if !selectedCandidate}
        <div class="mm-empty">Pick a match to preview chapter number mapping.</div>
      {:else if previewLoading}
        <div class="mm-empty"><Loader2 size={18} class="spin" /> Loading target chapters...</div>
      {:else}
        <h3 class="mm-preview-title">{(previewDetails || selectedCandidate).title}</h3>
        <span class="mm-cand-src">{selectedCandidate.source_id}</span>

        {#if previewErr}
          <div class="mm-err">{previewErr}</div>
        {/if}

        <div class="mm-stats">
          <div class="mm-stat">
            <span class="mm-stat-label">Source Chapters</span>
            <span class="mm-stat-val">{matchedPreview.oldCount}</span>
          </div>
          <div class="mm-stat">
            <span class="mm-stat-label">Target Chapters</span>
            <span class="mm-stat-val">{matchedPreview.newCount}</span>
          </div>
          <div class="mm-stat">
            <span class="mm-stat-label">Matching Numbers</span>
            <span class="mm-stat-val">{matchedPreview.overlap}</span>
          </div>
        </div>

        <div class="mm-summary">
          <CheckCircle size={14} class="mm-accent" />
          <span>
            {oldReadCount} read {oldReadCount === 1 ? 'chapter' : 'chapters'} will be mapped by chapter number.
            {#if oldProgressChapterNum !== null}
              {#if matchedPreview.progMatch}
                Progress continues at <strong>{matchedPreview.progMatch.title}</strong>.
              {:else}
                No exact match for chapter #{oldProgressChapterNum}.
              {/if}
            {/if}
          </span>
        </div>

        <button
          type="button"
          class="mm-confirm"
          disabled={migrating || previewChapters.length === 0}
          onclick={confirmMigration}
        >
          {migrating ? 'Migrating...' : `Migrate to ${selectedCandidate.source_id}`}
        </button>
      {/if}
    </div>
  </div>
</div>

<style>
  .migrate-modal {
    width: min(760px, 95vw);
    max-height: 85vh;
    background: var(--z-surface);
    border: 1px solid var(--z-border-hover);
    border-radius: var(--z-radius-lg);
    padding: var(--z-space-5);
    display: flex;
    flex-direction: column;
    gap: var(--z-space-4);
    box-shadow: var(--z-shadow-card);
  }

  .mm-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .mm-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .mm-title-row h2 {
    font-size: var(--z-text-lg);
    font-weight: 700;
    color: var(--z-text);
  }

  :global(.mm-accent) {
    color: var(--z-accent);
    flex-shrink: 0;
  }

  .mm-close {
    width: 32px;
    height: 32px;
    border-radius: var(--z-radius-sm);
    color: var(--z-text-muted);
  }

  .mm-close:hover {
    background: var(--z-surface-raised);
    color: var(--z-text);
  }

  .mm-subtitle {
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
  }

  .mm-search {
    display: flex;
    align-items: center;
    gap: 8px;
    position: relative;
  }

  :global(.mm-search-icon) {
    position: absolute;
    left: 11px;
    color: var(--z-text-muted);
    pointer-events: none;
  }

  .mm-input {
    flex: 1;
    padding: 9px 12px 9px 34px;
    border-radius: var(--z-radius-md);
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    color: var(--z-text);
    font-size: var(--z-text-sm);
  }

  .mm-input:focus {
    border-color: var(--z-accent);
  }

  .mm-btn {
    padding: 9px 16px;
    border-radius: var(--z-radius-md);
    background: var(--z-accent);
    color: var(--z-accent-fg);
    font-size: var(--z-text-xs);
    font-weight: 600;
  }

  .mm-btn:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  .mm-err {
    font-size: var(--z-text-xs);
    color: #ef4444;
    background: rgba(239, 68, 68, 0.12);
    border: 1px solid rgba(239, 68, 68, 0.25);
    border-radius: var(--z-radius-sm);
    padding: 8px 10px;
  }

  .mm-body {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--z-space-4);
    min-height: 260px;
    max-height: 440px;
    overflow: hidden;
  }

  .mm-results {
    display: flex;
    flex-direction: column;
    gap: 6px;
    overflow-y: auto;
    padding-right: 4px;
  }

  .mm-cand {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px;
    border-radius: var(--z-radius-md);
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    text-align: left;
    justify-content: flex-start;
  }

  .mm-cand.active {
    border-color: var(--z-accent);
    background: var(--z-accent-muted);
  }

  .mm-cover {
    width: 36px;
    height: 48px;
    border-radius: 5px;
    overflow: hidden;
    background: var(--z-bg);
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    color: var(--z-text-muted);
  }

  .mm-cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .mm-cand-info {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .mm-cand-title {
    font-size: var(--z-text-xs);
    font-weight: 600;
    color: var(--z-text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mm-cand-src {
    font-size: 11px;
    color: var(--z-text-muted);
    font-weight: 500;
  }

  .mm-preview {
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-md);
    padding: var(--z-space-4);
    display: flex;
    flex-direction: column;
    gap: var(--z-space-3);
    overflow-y: auto;
  }

  .mm-preview-title {
    font-size: var(--z-text-base);
    font-weight: 700;
    color: var(--z-text);
  }

  .mm-stats {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 8px;
  }

  .mm-stat {
    background: var(--z-bg);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-sm);
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .mm-stat-label {
    font-size: 10px;
    color: var(--z-text-muted);
  }

  .mm-stat-val {
    font-size: var(--z-text-base);
    font-weight: 700;
    color: var(--z-text);
  }

  .mm-summary {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
    line-height: 1.4;
  }

  .mm-confirm {
    margin-top: auto;
    padding: 10px 16px;
    border-radius: var(--z-radius-md);
    background: var(--z-accent);
    color: var(--z-accent-fg);
    font-size: var(--z-text-sm);
    font-weight: 600;
  }

  .mm-confirm:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .mm-empty {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    color: var(--z-text-muted);
    font-size: var(--z-text-xs);
    padding: 24px 12px;
    text-align: center;
    height: 100%;
  }

  :global(.spin) {
    animation: mm-spin 0.8s linear infinite;
  }

  @keyframes mm-spin {
    to { transform: rotate(360deg); }
  }

  @media (max-width: 640px) {
    .mm-body {
      grid-template-columns: 1fr;
    }
  }
</style>
