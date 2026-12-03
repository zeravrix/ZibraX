<script>
  import { onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { appState, goBack, openReader, notify, toChronologicalChapters, mediaUrl, plainSnapshot } from '../stores/app.svelte.js';
  import CloudflareGate from '../components/CloudflareGate.svelte';
  import { 
    ArrowLeft, Heart, Play, Download, BookOpen, 
    Check, ShieldAlert, CheckCircle, Clock, User
  } from 'lucide-svelte';

  let manga = appState.activeManga;
  let chapters = [];
  let loading = true;
  let isFavorite = false;
  let progress = null;
  let sortAscending = false;
  let chapterFilter = '';
  let showCookieModal = false;
  let readChapters = new Set();
  let downloadedIds = new Set();
  let queuingIds = new Set();

  async function refreshChapterBadges() {
    if (!manga) return;
    try {
      const [readIds, dls] = await Promise.all([
        invoke('get_read_chapters', { mangaId: manga.id }),
        invoke('get_downloaded_chapters'),
      ]);
      readChapters = new Set(readIds || []);
      downloadedIds = new Set((dls || []).map(d => d.chapter_id));
      let changed = false;
      for (const id of downloadedIds) {
        if (queuingIds.delete(id)) changed = true;
      }
      if (changed) queuingIds = new Set(queuingIds);
    } catch (_) {}
  }

  async function loadDetails() {
    if (!manga) return;
    loading = true;
    try {
      invoke('record_history', { manga: plainSnapshot(manga) }).catch(() => {});
      isFavorite = await invoke('is_favorite', { mangaId: manga.id });
      progress = await invoke('get_reading_progress', { mangaId: manga.id });

      // Fetch enriched details from source
      try {
        const wasCompleted = manga.status === 'COMPLETED';
        const enriched = await invoke('get_manga_details', {
          sourceId: manga.source_id,
          manga: plainSnapshot(manga),
        });
        if (wasCompleted) {
          enriched.status = 'COMPLETED';
        }
        manga = enriched;
        appState.activeManga = enriched;
        invoke('record_history', { manga: plainSnapshot(enriched) }).catch(() => {});
      } catch (e) {
        console.warn('Enriched details fetch note:', e);
      }

      // Fetch chapters & badges
      chapters = await invoke('get_chapters', {
        sourceId: manga.source_id,
        manga: plainSnapshot(manga),
      });
      await refreshChapterBadges();
    } catch (e) {
      console.error('Failed to load manga details:', e);
      notify('Failed to load details: ' + e);
    } finally {
      loading = false;
    }
  }

  async function handleDownloadChapter(chapter) {
    if (!manga || downloadedIds.has(chapter.id) || queuingIds.has(chapter.id)) return;
    queuingIds.add(chapter.id);
    queuingIds = new Set(queuingIds);
    try {
      await invoke('queue_download', { manga: plainSnapshot(manga), chapter: plainSnapshot(chapter) });
      notify(`Queued download: ${chapter.title}`);
      setTimeout(refreshChapterBadges, 2500);
    } catch (e) {
      notify('Download error: ' + e);
      queuingIds.delete(chapter.id);
      queuingIds = new Set(queuingIds);
    }
  }

  function handleSolveCloudflare() {
    if (!manga) return;
    showCookieModal = true;
  }

  async function handleToggleFavorite() {
    if (!manga) return;
    try {
      isFavorite = await invoke('toggle_favorite', { manga: plainSnapshot(manga) });
      notify(isFavorite ? 'Added to favourites' : 'Removed from favourites');
    } catch (e) {
      notify('Error updating favourite: ' + e);
    }
  }

  async function handleMarkChapterRead(chapter) {
    if (!manga || !chapter || readChapters.has(chapter.id)) return;
    try {
      await invoke('mark_chapter_read', {
        manga: plainSnapshot(manga),
        chapter: plainSnapshot(chapter),
        totalPages: null,
      });
      readChapters.add(chapter.id);
      readChapters = new Set(readChapters);
      notify(`Marked "${chapter.title}" as read`);
    } catch (e) {
      notify('Error marking chapter read: ' + e);
    }
  }

  function handleStartReading() {
    if (chapters.length === 0) return;
    const chronological = toChronologicalChapters(chapters);
    let target = chronological[0];
    let startPage = 0;
    if (progress && progress.chapter_id) {
      const found = chronological.find(c => c.id === progress.chapter_id);
      if (found) {
        target = found;
        startPage = progress.page_index || 0;
      }
    }
    openReader(manga, target, startPage, chapters);
  }

  async function handleToggleStatus() {
    if (!manga) return;
    const nextStatus = manga.status === 'COMPLETED' ? 'READING' : 'COMPLETED';
    try {
      await invoke('set_manga_status', {
        mangaId: manga.id,
        status: nextStatus,
        manga: plainSnapshot(manga),
      });
      manga.status = nextStatus;
      appState.activeManga = { ...plainSnapshot(manga) };
      notify(`Status: ${nextStatus === 'COMPLETED' ? 'Completed' : 'Reading'}`);
    } catch (e) {
      notify('Failed to update status: ' + e);
    }
  }

  $: coverReferer = manga
    ? manga.url || (typeof manga.id === 'string' && /^https?:\/\//i.test(manga.id) ? manga.id : null)
    : null;

  $: displayedChapters = (() => {
    let list = [...chapters].filter(c => !chapterFilter || c.title.toLowerCase().includes(chapterFilter.toLowerCase()));
    return sortAscending ? list.reverse() : list;
  })();

  onMount(() => {
    loadDetails();
  });
</script>

{#if manga}
  <div class="details-view">
    <!-- Top Bar -->
    <div class="top-nav">
      <button class="nav-btn" on:click={goBack} title="Back">
        <ArrowLeft size={20} strokeWidth={2} />
      </button>
      <span class="nav-title">{manga.title}</span>
      <button class="nav-btn" class:active={isFavorite} on:click={handleToggleFavorite} title="Favourite">
        <Heart size={20} fill={isFavorite ? "currentColor" : "none"} strokeWidth={2} />
      </button>
    </div>

    <!-- Hero Backdrop Banner -->
    <div class="hero-section">
      {#if manga.cover_url}
        <div class="backdrop" style:background-image="url('{mediaUrl(manga.cover_url, coverReferer, 'cover')}')"></div>
      {/if}
      <div class="backdrop-overlay"></div>

      <div class="hero-content">
        <div class="cover-card">
          {#if manga.cover_url}
            <img src={mediaUrl(manga.cover_url, coverReferer, 'cover')} alt={manga.title} />
          {:else}
            <div class="placeholder"><BookOpen size={40} /></div>
          {/if}
        </div>

        <div class="hero-info">
          <div class="tags-row">
            {#if manga.is_manhwa}
              <span class="badge manhwa">Manhwa</span>
            {/if}
            {#if manga.status}
              <span class="badge status">{manga.status}</span>
            {/if}
            <span class="badge source">{manga.source_id.replace(/^[^:]+:/, '')}</span>
          </div>

          <h1 class="manga-title">{manga.title}</h1>

          <div class="meta-row">
            {#if manga.author}
              <span class="meta-item"><User size={15} /> {manga.author}</span>
            {/if}
            <span class="meta-item"><BookOpen size={15} /> {chapters.length} Chapters</span>
          </div>

          <div class="genres-row">
            {#each (manga.genres || []) as genre}
              <span class="genre-pill">{genre}</span>
            {/each}
          </div>

          <div class="actions-row">
            <button class="primary-btn" on:click={handleStartReading} disabled={chapters.length === 0}>
              <Play size={18} fill="currentColor" />
              <span>{progress ? 'Continue Reading' : 'Start Reading'}</span>
            </button>
            <button class="status-btn" class:completed={manga.status === 'COMPLETED'} on:click={handleToggleStatus} title="Toggle Reading or Completed status">
              {#if manga.status === 'COMPLETED'}
                <CheckCircle size={16} />
                <span>Completed</span>
              {:else}
                <Clock size={16} />
                <span>Reading</span>
              {/if}
            </button>
            <button class="follow-btn" class:fav={isFavorite} on:click={handleToggleFavorite} title={isFavorite ? "Unfollow manga" : "Follow manga"}>
              <Heart size={16} fill={isFavorite ? "currentColor" : "none"} />
              <span>{isFavorite ? 'Following' : 'Follow'}</span>
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- Description & Chapters -->
    <div class="body-section">
      {#if manga.description}
        <div class="description-box">
          <h3 class="section-title">Synopsis</h3>
          <p class="description-text">{manga.description}</p>
        </div>
      {/if}

      <div class="chapters-header">
        <h3 class="section-title">Chapters ({displayedChapters.length})</h3>
        <div class="chapter-controls">
          <input
            type="search"
            class="ch-filter-input"
            placeholder="Filter chapters..."
            aria-label="Filter chapters"
            bind:value={chapterFilter}
          />
          <button type="button" class="sort-toggle" on:click={() => sortAscending = !sortAscending}>
            {sortAscending ? 'Oldest First' : 'Newest First'}
          </button>
        </div>
      </div>

      {#if loading}
        <div class="loading-chapters">
          <div class="spinner"></div>
          <p>Fetching chapter list...</p>
        </div>
      {:else if displayedChapters.length === 0}
        <div class="empty-cf-banner">
          <ShieldAlert size={28} class="empty-cf-icon" />
          <div class="empty-cf-info">
            <h3 class="empty-cf-title">No chapters available or access restricted</h3>
            <p class="empty-cf-desc">If this source is protected by Cloudflare Turnstile, click below to open Z Browser and pass the check.</p>
          </div>
          <button type="button" class="empty-cf-action" on:click={handleSolveCloudflare}>
            <ShieldAlert size={16} />
            Pass Cloudflare (Z Browser)
          </button>
        </div>
      {:else}
        <div class="chapters-list">
          {#each displayedChapters as chapter (chapter.id)}
            {@const isRead = readChapters.has(chapter.id)}
            {@const isDownloaded = downloadedIds.has(chapter.id)}
            <div
              class="chapter-row"
              class:current={progress?.chapter_id === chapter.id}
              class:read={isRead}
            >
              <button
                type="button"
                class="chapter-open-btn"
                on:click={() => openReader(manga, chapter, 0, chapters)}
              >
                <div class="chapter-info">
                  <span class="chapter-name">{chapter.title}</span>
                  {#if chapter.upload_date}
                    <span class="chapter-date">
                      {new Date(chapter.upload_date).toLocaleDateString()}
                    </span>
                  {/if}
                </div>
                <div class="chapter-actions">
                  {#if progress?.chapter_id === chapter.id}
                    <span class="reading-badge">Reading</span>
                  {:else if isRead}
                    <span class="read-badge">Read</span>
                  {/if}
                  <Play size={16} class="play-icon" />
                </div>
              </button>
              <button
                type="button"
                class="ch-dl-btn"
                class:downloaded={isRead}
                title={isRead ? 'Marked as read' : 'Mark chapter as read'}
                aria-label={isRead ? `${chapter.title} already read` : `Mark ${chapter.title} as read`}
                disabled={isRead}
                on:click={() => handleMarkChapterRead(chapter)}
              >
                <CheckCircle size={15} />
              </button>
              <button
                type="button"
                class="ch-dl-btn"
                class:downloaded={isDownloaded}
                title={isDownloaded ? 'Downloaded for offline reading' : 'Download chapter (.cbz)'}
                aria-label={isDownloaded ? `Downloaded ${chapter.title}` : `Download ${chapter.title}`}
                disabled={isDownloaded || queuingIds.has(chapter.id)}
                on:click={() => handleDownloadChapter(chapter)}
              >
                {#if isDownloaded}
                  <Check size={15} />
                {:else}
                  <Download size={15} />
                {/if}
              </button>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  </div>

  {#if showCookieModal}
    <div
      class="modal-backdrop"
      role="dialog"
      aria-modal="true"
      tabindex="-1"
      on:click|self={() => (showCookieModal = false)}
      on:keydown={(e) => e.key === 'Escape' && (showCookieModal = false)}
    >
      <CloudflareGate
        modal={true}
        sourceId={manga?.source_id || ''}
        sourceName={manga?.title || 'Source'}
        targetUrl={manga?.url || ''}
        onSolved={() => {
          showCookieModal = false;
          loadDetails();
        }}
        onRetry={() => {
          showCookieModal = false;
          loadDetails();
        }}
        onClose={() => (showCookieModal = false)}
      />
    </div>
  {/if}
{/if}

<style>
  .details-view {
    flex: 1;
    height: 100vh;
    overflow-y: auto;
    background: var(--z-bg);
  }

  .top-nav {
    position: sticky;
    top: 0;
    left: 0;
    right: 0;
    height: 56px;
    background: var(--z-surface-overlay);
    backdrop-filter: blur(16px);
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 var(--z-space-4);
    z-index: 40;
    border-bottom: 1px solid var(--z-border);
  }

  .nav-btn {
    width: 38px;
    height: 38px;
    border-radius: var(--z-radius-full);
    color: var(--z-text);
    transition: all var(--z-duration-fast) var(--z-ease-out);
  }

  .nav-btn:hover {
    background: var(--z-surface-raised);
  }

  .nav-btn.active {
    color: #ef4444;
  }

  .nav-title {
    font-size: var(--z-text-sm);
    font-weight: 600;
    color: var(--z-text);
    max-width: 60%;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .hero-section {
    position: relative;
    padding: var(--z-space-8) var(--z-space-8) var(--z-space-6);
    overflow: hidden;
  }

  .backdrop {
    position: absolute;
    inset: 0;
    background-size: cover;
    background-position: center;
    filter: blur(35px) brightness(0.25);
    transform: scale(1.1);
  }

  .backdrop-overlay {
    position: absolute;
    inset: 0;
    background: linear-gradient(180deg, transparent 0%, var(--z-bg) 100%);
  }

  .hero-content {
    position: relative;
    display: flex;
    gap: var(--z-space-6);
    max-width: 1100px;
    margin: 0 auto;
  }

  .cover-card {
    width: 220px;
    aspect-ratio: 13 / 18;
    border-radius: var(--z-radius-lg);
    overflow: hidden;
    box-shadow: 0 12px 36px rgba(0, 0, 0, 0.6);
    flex-shrink: 0;
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
  }

  .cover-card img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .hero-info {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: var(--z-space-3);
  }

  .tags-row {
    display: flex;
    gap: var(--z-space-2);
  }

  .badge {
    padding: 3px 10px;
    border-radius: var(--z-radius-full);
    font-size: var(--z-text-xs);
    font-weight: 600;
    text-transform: uppercase;
  }

  .badge.manhwa {
    background: var(--z-accent-muted);
    color: var(--z-accent);
  }

  .badge.status {
    background: rgba(34, 197, 94, 0.15);
    color: #22c55e;
  }

  .badge.source {
    background: var(--z-surface-raised);
    color: var(--z-text-muted);
  }

  .manga-title {
    font-size: var(--z-text-2xl);
    font-weight: 800;
    color: var(--z-text);
    line-height: 1.25;
  }

  .meta-row {
    display: flex;
    align-items: center;
    gap: var(--z-space-4);
    color: var(--z-text-muted);
    font-size: var(--z-text-sm);
  }

  .meta-item {
    display: flex;
    align-items: center;
    gap: var(--z-space-1);
  }

  .genres-row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--z-space-2);
    margin: var(--z-space-1) 0;
  }

  .genre-pill {
    padding: 4px 12px;
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-full);
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
  }

  .actions-row {
    display: flex;
    align-items: center;
    gap: var(--z-space-3);
    margin-top: var(--z-space-2);
  }

  .primary-btn {
    display: flex;
    align-items: center;
    gap: var(--z-space-2);
    padding: 12px 28px;
    background: var(--z-accent);
    color: var(--z-accent-fg, #ffffff);
    font-weight: 600;
    border-radius: var(--z-radius-md);
    box-shadow: 0 4px 16px var(--z-accent-glow);
    transition: all var(--z-duration-fast) var(--z-ease-out);
  }

  .primary-btn:hover:not(:disabled) {
    transform: translateY(-2px);
    box-shadow: 0 6px 20px var(--z-accent-glow);
  }

  .follow-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 44px;
    padding: 0 18px;
    border-radius: var(--z-radius-md);
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    color: var(--z-text);
    font-size: var(--z-text-sm);
    font-weight: 600;
    transition: all var(--z-duration-fast) var(--z-ease-out);
  }

  .follow-btn.fav {
    color: #f43f5e;
    background: rgba(244, 63, 94, 0.14);
    border-color: rgba(244, 63, 94, 0.4);
  }

  .follow-btn:hover {
    background: var(--z-border-hover);
    border-color: var(--z-accent);
  }

  .status-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 10px 18px;
    border-radius: var(--z-radius-md);
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    color: var(--z-text);
    font-size: var(--z-text-sm);
    font-weight: 600;
    cursor: pointer;
    transition: all var(--z-duration-fast) var(--z-ease-out);
  }

  .status-btn:hover {
    background: var(--z-border-hover);
    border-color: var(--z-accent);
  }

  .status-btn.completed {
    background: rgba(34, 197, 94, 0.16);
    border-color: #22c55e;
    color: #22c55e;
  }

  .empty-cf-banner {
    display: flex;
    align-items: center;
    gap: var(--z-space-4);
    background: rgba(139, 92, 246, 0.08);
    border: 1px solid rgba(139, 92, 246, 0.3);
    border-radius: var(--z-radius-lg);
    padding: var(--z-space-5) var(--z-space-6);
    margin: var(--z-space-6) 0;
  }

  :global(.empty-cf-icon) {
    color: #a78bfa;
    flex-shrink: 0;
  }

  .empty-cf-info {
    flex: 1;
  }

  .empty-cf-title {
    font-size: var(--z-text-base);
    font-weight: 700;
    color: var(--z-text);
    margin-bottom: 4px;
  }

  .empty-cf-desc {
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
    line-height: 1.5;
  }

  .empty-cf-action {
    display: flex;
    align-items: center;
    gap: 8px;
    background: #7c3aed;
    color: #ffffff;
    font-size: var(--z-text-xs);
    font-weight: 600;
    padding: 8px 16px;
    border-radius: var(--z-radius-md);
    border: none;
    cursor: pointer;
    white-space: nowrap;
    transition: background 0.2s;
  }

  .empty-cf-action:hover {
    background: #6d28d9;
  }

  .body-section {
    max-width: 1100px;
    margin: 0 auto;
    padding: var(--z-space-6) var(--z-space-8) var(--z-space-8);
  }

  .description-box {
    margin-bottom: var(--z-space-6);
  }

  .section-title {
    font-size: var(--z-text-lg);
    font-weight: 700;
    margin-bottom: var(--z-space-3);
  }

  .description-text {
    font-size: var(--z-text-sm);
    color: var(--z-text-muted);
    line-height: 1.7;
    white-space: pre-line;
  }

  .chapters-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: var(--z-space-3);
    border-bottom: 1px solid var(--z-border);
    padding-bottom: var(--z-space-2);
  }

  .sort-toggle {
    font-size: var(--z-text-xs);
    color: var(--z-accent);
    font-weight: 600;
    padding: 4px 8px;
    border-radius: var(--z-radius-sm);
  }

  .chapters-list {
    display: flex;
    flex-direction: column;
    gap: var(--z-space-2);
  }

  .chapter-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 4px 8px 4px 4px;
    background: var(--z-surface);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-md);
    transition: all var(--z-duration-fast) var(--z-ease-out);
  }

  .chapter-row.read {
    opacity: 0.72;
  }

  .chapter-row:hover {
    background: var(--z-surface-raised);
    border-color: var(--z-border-hover);
    opacity: 1;
  }

  .chapter-row.current {
    border-color: var(--z-accent);
    background: var(--z-accent-muted);
    opacity: 1;
  }

  .chapter-open-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--z-space-2) var(--z-space-3);
    text-align: left;
  }

  .ch-filter-input {
    background: var(--z-surface);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-full);
    padding: 5px 12px;
    font-size: var(--z-text-xs);
    color: var(--z-text);
    width: 160px;
  }

  .ch-filter-input:focus {
    border-color: var(--z-accent);
  }

  .chapter-controls {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .ch-dl-btn {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    color: var(--z-text-muted);
    background: var(--z-surface-raised);
    flex-shrink: 0;
    transition: all 0.15s ease;
  }

  .ch-dl-btn:hover:not(:disabled) {
    color: var(--z-accent);
    background: var(--z-accent-muted);
  }

  .ch-dl-btn.downloaded {
    color: #10b981;
    background: rgba(16, 185, 129, 0.14);
  }

  .read-badge {
    font-size: var(--z-text-xs);
    background: var(--z-surface-raised);
    color: var(--z-text-muted);
    padding: 2px 8px;
    border-radius: var(--z-radius-full);
    font-weight: 500;
  }

  .chapter-info {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
  }

  .chapter-name {
    font-size: var(--z-text-sm);
    font-weight: 500;
    color: var(--z-text);
  }

  .chapter-date {
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
  }

  .chapter-actions {
    display: flex;
    align-items: center;
    gap: var(--z-space-3);
    color: var(--z-text-muted);
  }

  .reading-badge {
    font-size: var(--z-text-xs);
    background: var(--z-accent);
    color: #ffffff;
    padding: 2px 8px;
    border-radius: var(--z-radius-full);
    font-weight: 600;
  }

  .loading-chapters {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    height: 200px;
    gap: var(--z-space-3);
    color: var(--z-text-muted);
  }

  .spinner {
    width: 28px;
    height: 28px;
    border: 3px solid var(--z-border);
    border-top-color: var(--z-accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  .modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 1000;
    background: rgba(0, 0, 0, 0.7);
    backdrop-filter: blur(8px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--z-space-4);
  }
</style>
