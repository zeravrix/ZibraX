<script>
  import { onDestroy, onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { appState, goBack, openReader, notify, toChronologicalChapters, mediaUrl, plainSnapshot } from '../stores/app.svelte.js';
  import { computeMangaProgressRatio, computeVirtualWindow, findChapterJumpIndex } from '../utils/readerNav.js';
  import CloudflareGate from '../components/CloudflareGate.svelte';
  import ContextMenu from '../components/ContextMenu.svelte';
  import MigrateSourceModal from '../components/MigrateSourceModal.svelte';
  import { 
    ArrowLeft, Heart, Play, Download, BookOpen, 
    Check, ShieldAlert, CheckCircle, Clock, User, MoreVertical, ArrowRightLeft
  } from 'lucide-svelte';

  const CHAPTER_ROW_STEP = 60;

  let manga = appState.activeManga;
  let chapters = [];
  let chaptersError = null;
  let chaptersIncomplete = false;
  let chaptersStreaming = false;
  let activeChapterReqId = null;
  let unlistenChunks = null;
  let unlistenDetails = null;
  let unlistenChaptersUpdated = null;
  let loading = true;
  let isFavorite = false;
  let progress = null;
  let sortAscending = false;
  let chapterFilter = '';
  let jumpChapterInput = '';
  let highlightedChapterId = null;
  let showCookieModal = false;
  let showMoreMenu = false;
  let moreMenuPos = { x: 0, y: 0 };
  let showMigrateModal = false;
  let readChapters = new Set();

  function openMoreMenu(e) {
    e.stopPropagation();
    const rect = e.currentTarget.getBoundingClientRect();
    moreMenuPos = { x: rect.left, y: rect.bottom + 6 };
    showMoreMenu = !showMoreMenu;
  }

  $: moreMenuItems = [
    {
      label: 'Migrate Source',
      icon: ArrowRightLeft,
      action: () => {
        showMigrateModal = true;
      },
    },
  ];

  async function handleMigrated(newManga) {
    showMigrateModal = false;
    manga = newManga;
    appState.activeManga = newManga;
    await loadDetails();
  }
  let downloadedIds = new Set();
  let queuingIds = new Set();
  let detailsViewEl = null;
  let chaptersHostEl = null;
  let relScrollTop = 0;
  let viewportH = 720;
  let scrollRaf = null;
  let highlightTimer = null;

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

  function mergeChapterChunk(existing, incoming) {
    if (!Array.isArray(incoming) || incoming.length === 0) return existing;
    const seen = new Set(existing.map(c => c.id));
    const added = incoming.filter(c => !seen.has(c.id));
    return added.length > 0 ? [...existing, ...added] : existing;
  }

  async function loadDetails() {
    if (!manga) return;
    loading = true;
    chaptersError = null;
    chaptersIncomplete = false;
    chaptersStreaming = false;
    chapters = [];
    const reqId = `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    activeChapterReqId = reqId;
    chaptersStreaming = true;

    try {
      invoke('record_history', { manga: plainSnapshot(manga) }).catch(() => {});

      const metaPromise = Promise.allSettled([
        invoke('is_favorite', { mangaId: manga.id }).then((v) => { isFavorite = v; }),
        invoke('get_reading_progress', { mangaId: manga.id }).then((p) => { progress = p; }),
        refreshChapterBadges(),
      ]);

      const prevUserStatus = manga.user_status || null;
      const detailsPromise = invoke('get_manga_details', {
        sourceId: manga.source_id,
        manga: plainSnapshot(manga),
      })
        .then((enriched) => {
          if (!enriched.user_status && prevUserStatus) {
            enriched.user_status = prevUserStatus;
          }
          if (chapters.length > 0) {
            enriched.cached_chapter_count = chapters.length;
          }
          manga = enriched;
          appState.activeManga = enriched;
          invoke('record_history', { manga: plainSnapshot(enriched) }).catch(() => {});
        })
        .catch((e) => {
          console.warn('Enriched details fetch note:', e);
        });

      const chaptersPromise = invoke('get_chapters', {
        sourceId: manga.source_id,
        manga: plainSnapshot(manga),
        requestId: reqId,
      })
        .then((res) => {
          const list = Array.isArray(res) ? res : (res?.chapters || []);
          chapters = list;
          chaptersIncomplete = Boolean(res?.incomplete);
          if (chapters.length > 0) {
            manga = { ...manga, cached_chapter_count: chapters.length };
          }
        })
        .catch((e) => {
          chapters = [];
          chaptersError = String(e);
        })
        .finally(() => {
          chaptersStreaming = false;
          if (activeChapterReqId === reqId) activeChapterReqId = null;
          loading = false;
          tick().then(syncVirtualMetrics);
        });

      await Promise.allSettled([metaPromise, detailsPromise, chaptersPromise]);
      await refreshChapterBadges();
    } catch (e) {
      console.error('Failed to load manga details:', e);
      notify('Failed to load details: ' + e);
    } finally {
      chaptersStreaming = false;
      loading = false;
      tick().then(syncVirtualMetrics);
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
    const nextStatus = manga.user_status === 'COMPLETED' ? 'READING' : 'COMPLETED';
    try {
      await invoke('set_manga_status', {
        mangaId: manga.id,
        status: nextStatus,
        manga: plainSnapshot(manga),
      });
      manga = { ...manga, user_status: nextStatus };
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
    const filter = chapterFilter.trim().toLowerCase();
    let list = filter
      ? chapters.filter(c => (c.title || '').toLowerCase().includes(filter))
      : [...chapters];
    return sortAscending ? list.reverse() : list;
  })();

  $: readPct = Math.round(
    computeMangaProgressRatio({
      cached_chapter_count: chapters.length || manga?.cached_chapter_count || 0,
      read_chapters: readChapters.size,
      page_index: progress?.page_index || 0,
      total_pages: progress?.total_pages || 0,
    }) * 100
  );

  $: chapterWin = computeVirtualWindow(displayedChapters.length, relScrollTop, viewportH, CHAPTER_ROW_STEP, 10);
  $: visibleChapters = displayedChapters.slice(chapterWin.startIndex, chapterWin.endIndex);

  function getChaptersTopOffset() {
    if (!detailsViewEl || !chaptersHostEl) return 0;
    return detailsViewEl.scrollTop + chaptersHostEl.getBoundingClientRect().top - detailsViewEl.getBoundingClientRect().top;
  }

  function syncVirtualMetrics() {
    if (!detailsViewEl) return;
    viewportH = Math.max(360, detailsViewEl.clientHeight || 720);
    relScrollTop = Math.max(0, detailsViewEl.scrollTop - getChaptersTopOffset());
  }

  function handleDetailsScroll() {
    if (scrollRaf !== null) return;
    scrollRaf = requestAnimationFrame(() => {
      scrollRaf = null;
      syncVirtualMetrics();
    });
  }

  async function jumpToChapter() {
    const idx = findChapterJumpIndex(displayedChapters, jumpChapterInput);
    if (idx < 0 || !detailsViewEl) {
      notify('Chapter not found');
      return;
    }
    await tick();
    const targetTop = Math.max(0, getChaptersTopOffset() + idx * CHAPTER_ROW_STEP - Math.round(viewportH * 0.25));
    detailsViewEl.scrollTo({ top: targetTop, behavior: 'smooth' });
    highlightedChapterId = displayedChapters[idx].id;
    syncVirtualMetrics();
    if (highlightTimer) clearTimeout(highlightTimer);
    highlightTimer = setTimeout(() => {
      highlightedChapterId = null;
    }, 2200);
  }

  onMount(async () => {
    window.addEventListener('resize', syncVirtualMetrics);
    unlistenChunks = await listen('chapters-chunk', (event) => {
      const payload = event.payload || {};
      if (!activeChapterReqId || payload.request_id !== activeChapterReqId) return;
      const incoming = payload.chapters || [];
      if (incoming.length > 0) {
        chapters = mergeChapterChunk(chapters, incoming);
        loading = false;
        tick().then(syncVirtualMetrics);
      }
    });
    unlistenDetails = await listen('manga-details-updated', (event) => {
      const fresh = event.payload;
      if (!fresh || !manga || fresh.id !== manga.id) return;
      manga = fresh;
      appState.activeManga = fresh;
    });
    unlistenChaptersUpdated = await listen('chapters-updated', (event) => {
      const payload = event.payload || {};
      if (!manga || payload.manga_id !== manga.id) return;
      const list = payload.chapters || [];
      if (list.length > 0) {
        chapters = list;
        chaptersIncomplete = Boolean(payload.incomplete);
        manga = { ...manga, cached_chapter_count: list.length };
        tick().then(syncVirtualMetrics);
      }
    });
    await loadDetails();
    await tick();
    syncVirtualMetrics();
  });

  onDestroy(() => {
    window.removeEventListener('resize', syncVirtualMetrics);
    unlistenChunks?.();
    unlistenDetails?.();
    unlistenChaptersUpdated?.();
    activeChapterReqId = null;
    if (scrollRaf !== null) cancelAnimationFrame(scrollRaf);
    if (highlightTimer) clearTimeout(highlightTimer);
  });
</script>

{#if manga}
  <div class="details-view" bind:this={detailsViewEl} on:scroll={handleDetailsScroll}>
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
        <div class="backdrop" style:background-image="url('{mediaUrl(manga.cover_url, coverReferer, 'cover', null, manga.id, manga.source_id)}')"></div>
      {/if}
      <div class="backdrop-overlay"></div>

      <div class="hero-content">
        <div class="cover-card">
          {#if manga.cover_url}
            <img src={mediaUrl(manga.cover_url, coverReferer, 'cover', null, manga.id, manga.source_id)} alt={manga.title} />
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
            <span class="meta-item">
              <BookOpen size={15} />
              {chapters.length} Chapters{#if readChapters.size > 0 && chapters.length > 0} · {readPct}% read{/if}
            </span>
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
            <button class="status-btn" class:completed={manga.user_status === 'COMPLETED'} on:click={handleToggleStatus} title="Toggle Reading or Completed status">
              {#if manga.user_status === 'COMPLETED'}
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
            <button
              type="button"
              class="more-btn"
              aria-label="More actions"
              title="More actions"
              on:click={openMoreMenu}
            >
              <MoreVertical size={18} />
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- Description & Chapters -->
    <div class="body-section">
      {#if chaptersError && !loading}
        <div class="source-alert" role="alert">
          <ShieldAlert size={16} class="source-alert-icon" />
          <span class="source-alert-text">Source verification or network check required to load chapters.</span>
          <button type="button" class="source-alert-btn" on:click={handleSolveCloudflare}>
            Verify Source
          </button>
        </div>
      {:else if chaptersIncomplete && !chaptersStreaming}
        <div class="source-alert" role="status">
          <ShieldAlert size={16} class="source-alert-icon" />
          <span class="source-alert-text">Chapter list incomplete — some pages failed to load.</span>
          <button type="button" class="source-alert-btn" on:click={loadDetails}>
            Retry
          </button>
        </div>
      {/if}

      {#if manga.description}
        <div class="description-box">
          <h3 class="section-title">Synopsis</h3>
          <p class="description-text">{manga.description}</p>
        </div>
      {/if}

      <div class="chapters-header">
        <h3 class="section-title">Chapters ({displayedChapters.length})</h3>
        <div class="chapter-controls">
          <form class="ch-jump-form" on:submit|preventDefault={jumpToChapter}>
            <input
              type="text"
              class="ch-jump-input"
              placeholder="Jump #..."
              aria-label="Jump to chapter number"
              bind:value={jumpChapterInput}
            />
            <button type="submit" class="ch-jump-btn">Go</button>
          </form>
          <input
            type="search"
            class="ch-filter-input"
            placeholder="Filter chapters..."
            aria-label="Filter chapters"
            bind:value={chapterFilter}
            on:input={() => tick().then(syncVirtualMetrics)}
          />
          <button
            type="button"
            class="sort-toggle"
            on:click={() => { sortAscending = !sortAscending; tick().then(syncVirtualMetrics); }}
          >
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
        <div class="empty-chapters-state">
          <p>{chaptersError ? 'Unable to load chapters until verification completes.' : chapterFilter ? 'No chapters match your filter.' : 'No chapters found.'}</p>
        </div>
      {:else}
        <div
          class="chapters-virtual-host"
          bind:this={chaptersHostEl}
          style="height: {chapterWin.totalHeight}px;"
        >
          <div
            class="chapters-list chapters-virtual-window"
            style="transform: translateY({chapterWin.offsetTop}px);"
          >
            {#each visibleChapters as chapter (chapter.id)}
              {@const isRead = readChapters.has(chapter.id)}
              {@const isDownloaded = downloadedIds.has(chapter.id)}
              <div
                class="chapter-row"
                class:current={progress?.chapter_id === chapter.id}
                class:highlighted={highlightedChapterId === chapter.id}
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

  {#if showMoreMenu}
    <ContextMenu
      x={moreMenuPos.x}
      y={moreMenuPos.y}
      items={moreMenuItems}
      onClose={() => (showMoreMenu = false)}
    />
  {/if}

  {#if showMigrateModal}
    <div
      class="modal-backdrop"
      role="dialog"
      aria-modal="true"
      tabindex="-1"
      on:click|self={() => (showMigrateModal = false)}
      on:keydown={(e) => e.key === 'Escape' && (showMigrateModal = false)}
    >
      <MigrateSourceModal
        sourceManga={manga}
        oldChapters={chapters}
        oldReadCount={readChapters.size}
        oldProgressChapterNum={progress?.chapter_number ?? null}
        onClose={() => (showMigrateModal = false)}
        onMigrated={handleMigrated}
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

  .more-btn {
    width: 44px;
    height: 44px;
    border-radius: var(--z-radius-md);
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    color: var(--z-text);
    transition: all var(--z-duration-fast) var(--z-ease-out);
  }

  .more-btn:hover {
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

  .source-alert {
    display: flex;
    align-items: center;
    gap: 10px;
    background: var(--z-surface);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-md);
    padding: 10px 14px;
    margin-bottom: var(--z-space-4);
  }

  :global(.source-alert-icon) {
    color: var(--z-text-muted);
    flex-shrink: 0;
  }

  .source-alert-text {
    flex: 1;
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
  }

  .source-alert-btn {
    background: var(--z-surface-raised);
    border: 1px solid var(--z-border);
    color: var(--z-text);
    font-size: var(--z-text-xs);
    font-weight: 600;
    padding: 6px 12px;
    border-radius: var(--z-radius-sm);
    cursor: pointer;
    white-space: nowrap;
    transition: border-color 0.15s ease, background 0.15s ease;
  }

  .source-alert-btn:hover {
    border-color: var(--z-border-hover);
    background: var(--z-border-hover);
  }

  .empty-chapters-state {
    padding: var(--z-space-6) 0;
    text-align: center;
    font-size: var(--z-text-sm);
    color: var(--z-text-muted);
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

  .chapters-virtual-host {
    position: relative;
    width: 100%;
    overflow: hidden;
  }

  .chapters-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .chapters-virtual-window {
    will-change: transform;
  }

  .chapter-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 52px;
    box-sizing: border-box;
    padding: 4px 8px 4px 4px;
    background: var(--z-surface);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-md);
    transition: background var(--z-duration-fast) var(--z-ease-out), border-color var(--z-duration-fast) var(--z-ease-out);
  }

  .chapter-row.read {
    opacity: 0.72;
  }

  .chapter-row:hover {
    background: var(--z-surface-raised);
    border-color: var(--z-border-hover);
    opacity: 1;
  }

  .chapter-row.current,
  .chapter-row.highlighted {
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
    padding: 4px var(--z-space-3);
    text-align: left;
  }

  .ch-jump-form {
    display: flex;
    align-items: center;
    background: var(--z-surface);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-full);
    overflow: hidden;
  }

  .ch-jump-input {
    width: 72px;
    padding: 5px 8px 5px 10px;
    font-size: var(--z-text-xs);
    color: var(--z-text);
    background: transparent;
    border: none;
    outline: none;
  }

  .ch-jump-btn {
    padding: 5px 10px;
    font-size: var(--z-text-xs);
    font-weight: 600;
    color: var(--z-text);
    background: var(--z-surface-raised);
    border: none;
    cursor: pointer;
  }

  .ch-filter-input {
    background: var(--z-surface);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-full);
    padding: 5px 12px;
    font-size: var(--z-text-xs);
    color: var(--z-text);
    width: 150px;
  }

  .ch-filter-input:focus {
    border-color: var(--z-accent);
  }

  .chapter-controls {
    display: flex;
    flex-wrap: wrap;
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
    gap: 2px;
    min-width: 0;
    overflow: hidden;
  }

  .chapter-name {
    font-size: var(--z-text-sm);
    font-weight: 500;
    color: var(--z-text);
    max-width: 100%;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .chapter-date {
    font-size: 11px;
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
    color: var(--z-accent-fg, #ffffff);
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
