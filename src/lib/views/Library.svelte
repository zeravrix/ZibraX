<script>
  import { onDestroy, onMount } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import CoverGrid from '../components/CoverGrid.svelte';
  import SearchBar from '../components/SearchBar.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import { appState, notify, openReader, navigate, mediaUrl, plainSnapshot, toChronologicalChapters } from '../stores/app.svelte.js';
  import { groupFeedItemsByDate, groupHistoryByDate, computeMangaProgressRatio } from '../utils/readerNav.js';
  import { Heart, History, Trash2, Rss, Download, BookOpen, X, ChevronDown, ChevronRight } from 'lucide-svelte';

  export let mode = 'history'; // 'history' | 'favorites' | 'feed' | 'downloads'

  let mangas = [];
  let feedItems = [];
  let feedRefreshing = false;
  let downloadItems = [];
  let collapsedGroups = new Set();
  let loading = true;
  let searchQuery = '';
  let activeFilter = 'ALL'; // 'ALL' | 'READING' | 'COMPLETED'
  let progressMap = {};
  let favoritesSet = new Set();
  let unlistenDownloads = null;

  async function mapConcurrent(items, limit, worker) {
    const out = [];
    let cursor = 0;
    const runners = Array.from({ length: Math.min(limit, items.length) }, async () => {
      while (cursor < items.length) {
        const idx = cursor++;
        const res = await worker(items[idx]);
        if (res) out.push(res);
      }
    });
    await Promise.all(runners);
    return out;
  }

  async function refreshDownloadsOnly() {
    try {
      const dls = await invoke('get_downloads');
      downloadItems = dls;
      const seen = new Map();
      for (const d of dls) {
        if (!seen.has(d.manga_id)) {
          seen.set(d.manga_id, {
            id: d.manga_id,
            title: d.manga_title || 'Downloaded Title',
            cover_url: d.cover_url || '',
            source_id: d.source_id,
            url: ''
          });
        }
      }
      mangas = Array.from(seen.values());
    } catch (_) {
      downloadItems = [];
      mangas = [];
    }
  }

  function cacheEntryToFeedItem(entry) {
    return {
      manga: {
        id: entry.manga_id,
        source_id: entry.source_id,
        title: entry.manga_title,
        cover_url: entry.cover_url || null,
        url: entry.manga_url || entry.manga_id,
        genres: [],
        description: '',
        is_manhwa: true,
      },
      chapter: {
        id: entry.chapter_id,
        manga_id: entry.manga_id,
        source_id: entry.source_id,
        title: entry.chapter_title,
        number: entry.chapter_number ?? null,
        upload_date: entry.upload_date ?? null,
        url: entry.chapter_url || entry.chapter_id,
      },
      chapters: null,
      cachedAt: entry.cached_at || 0,
    };
  }

  function buildFeedCacheEntry(manga, chapter, nowMs) {
    return {
      manga_id: manga.id,
      source_id: manga.source_id,
      manga_title: manga.title,
      cover_url: manga.cover_url || null,
      manga_url: manga.url || null,
      chapter_id: chapter.id,
      chapter_title: chapter.title,
      chapter_number: chapter.number ?? null,
      upload_date: chapter.upload_date ?? null,
      chapter_url: chapter.url || null,
      cached_at: nowMs,
    };
  }

  function mergeFeedItems(cachedItems, liveItems) {
    const byManga = new Map();
    for (const item of cachedItems) {
      if (item?.manga?.id) byManga.set(item.manga.id, item);
    }
    for (const item of liveItems) {
      if (item?.manga?.id) byManga.set(item.manga.id, item);
    }
    return Array.from(byManga.values());
  }

  async function loadCachedFeed() {
    try {
      const cached = await invoke('get_cached_feed');
      return Array.isArray(cached) ? cached.map(cacheEntryToFeedItem) : [];
    } catch (_) {
      return [];
    }
  }

  function resolveChapterFeedDate(chapter, prevCachedItem, nowMs) {
    if (Number(chapter?.upload_date) > 0) {
      return chapter;
    }
    const prevDate = Number(prevCachedItem?.chapter?.upload_date) || 0;
    if (prevCachedItem?.chapter?.id === chapter?.id && prevDate > 0) {
      return { ...chapter, upload_date: prevDate };
    }
    return { ...chapter, upload_date: nowMs };
  }

  async function fetchLiveFeedItems(favs, existingByManga) {
    const nowMs = Date.now();
    return mapConcurrent(favs, 6, async (m) => {
      try {
        const res = await invoke('get_chapters', { sourceId: m.source_id, manga: plainSnapshot(m) });
        const chs = Array.isArray(res) ? res : (res?.chapters || []);
        if (chs && chs.length > 0) {
          const chrono = toChronologicalChapters(chs);
          const newestRaw = chrono[chrono.length - 1] || chs[0];
          const newest = resolveChapterFeedDate(newestRaw, existingByManga.get(m.id), nowMs);
          return { manga: m, chapter: newest, chapters: chs, cachedAt: nowMs };
        }
      } catch (_) {}
      return null;
    });
  }

  async function persistFeedCache(liveItems) {
    if (!liveItems || liveItems.length === 0) return;
    const nowMs = Date.now();
    const entries = liveItems.map(item => buildFeedCacheEntry(item.manga, item.chapter, nowMs));
    try {
      await invoke('save_feed_cache', { entries });
    } catch (_) {}
  }

  async function loadFeed(favs) {
    const cached = await loadCachedFeed();
    const existingByManga = new Map(cached.map(item => [item.manga.id, item]));
    if (cached.length > 0) {
      feedItems = cached;
      loading = false;
    }
    feedRefreshing = true;
    try {
      const liveItems = await fetchLiveFeedItems(favs, existingByManga);
      feedItems = mergeFeedItems(cached, liveItems);
      await persistFeedCache(liveItems);
    } finally {
      feedRefreshing = false;
    }
  }

  function applyProgressSummaries(summaries) {
    const nextMap = {};
    for (const [id, summary] of Object.entries(summaries || {})) {
      const ratio = computeMangaProgressRatio(summary);
      if (ratio > 0) nextMap[id] = ratio;
    }
    progressMap = nextMap;
  }

  async function loadProgressSummaries() {
    try {
      const summaries = await invoke('get_progress_summaries');
      applyProgressSummaries(summaries);
      return summaries || {};
    } catch (_) {
      return {};
    }
  }

  async function refreshReadFavoritesChapterCounts(favs, summaries) {
    const tracked = favs.filter(m => (summaries?.[m.id]?.read_chapters || 0) > 0);
    if (tracked.length === 0) return;
    await mapConcurrent(tracked, 4, async (m) => {
      try {
        const res = await invoke('get_chapters', { sourceId: m.source_id, manga: plainSnapshot(m) });
        const chs = Array.isArray(res) ? res : (res?.chapters || []);
        if (chs && chs.length > 0) {
          const prev = summaries[m.id] || {};
          const ratio = computeMangaProgressRatio({ ...prev, cached_chapter_count: chs.length });
          if (ratio > 0) {
            progressMap = { ...progressMap, [m.id]: ratio };
          }
        }
      } catch (_) {}
    });
  }

  async function loadLibraryData() {
    loading = true;
    try {
      const favs = await invoke('get_favorites');
      favoritesSet = new Set(favs.map(m => m.id));

      if (mode === 'favorites') {
        mangas = favs;
      } else if (mode === 'feed') {
        mangas = favs;
        await loadFeed(favs);
      } else if (mode === 'downloads') {
        await refreshDownloadsOnly();
      } else {
        mangas = await invoke('get_history');
      }

      const summaries = await loadProgressSummaries();
      if (mode === 'favorites' || mode === 'history') {
        refreshReadFavoritesChapterCounts(favs, summaries);
      }
    } catch (e) {
      console.error('Failed to load library:', e);
      notify('Failed to load library data: ' + e);
    } finally {
      loading = false;
    }
  }

  async function handleCancelDownload(chapterId) {
    try {
      await invoke('cancel_download', { chapterId });
      downloadItems = downloadItems.filter(item => item.chapter_id !== chapterId);
      await refreshDownloadsOnly();
      notify('Download removed');
    } catch (e) {
      notify('Failed to cancel download: ' + e);
    }
  }

  async function handleDeleteDownload(dl) {
    if (!dl.archive_path) return;
    try {
      await invoke('delete_downloaded_chapter', { archivePath: dl.archive_path });
      downloadItems = downloadItems.filter(item => item.chapter_id !== dl.chapter_id);
      await refreshDownloadsOnly();
      notify(`Deleted "${dl.chapter_title}"`);
    } catch (e) {
      notify('Failed to delete archive: ' + e);
    }
  }

  async function handleDeleteMangaDownloads(group) {
    try {
      for (const ch of group.chapters) {
        if (ch.archive_path) {
          await invoke('delete_downloaded_chapter', { archivePath: ch.archive_path });
        } else {
          await invoke('cancel_download', { chapterId: ch.chapter_id });
        }
      }
      const removedIds = new Set(group.chapters.map(c => c.chapter_id));
      downloadItems = downloadItems.filter(item => !removedIds.has(item.chapter_id));
      await refreshDownloadsOnly();
      notify(`Deleted all downloads for "${group.manga_title}"`);
    } catch (e) {
      notify('Failed to delete manga downloads: ' + e);
    }
  }

  function toggleGroupCollapsed(key) {
    if (collapsedGroups.has(key)) {
      collapsedGroups.delete(key);
    } else {
      collapsedGroups.add(key);
    }
    collapsedGroups = new Set(collapsedGroups);
  }

  function extractChapterNum(dl) {
    if (typeof dl.chapter_number === 'number' && !Number.isNaN(dl.chapter_number)) {
      return dl.chapter_number;
    }
    const m = String(dl.chapter_title || '').match(/(\d+(?:\.\d+)?)/);
    return m ? parseFloat(m[1]) : Number.MAX_SAFE_INTEGER;
  }

  function handleReadDownloaded(dl, group = null) {
    const manga = {
      id: dl.manga_id,
      title: dl.manga_title,
      cover_url: group?.cover_url || dl.cover_url || null,
      source_id: dl.source_id,
      description: '',
      genres: [],
      is_manhwa: true,
    };
    const toChapterDto = (item) => ({
      id: item.chapter_id,
      manga_id: item.manga_id,
      title: item.chapter_title,
      number: item.chapter_number ?? extractChapterNum(item),
      source_id: item.source_id,
      is_locked: false,
    });
    const chapter = toChapterDto(dl);
    const completedList = (group?.chapters || [dl])
      .filter(c => c.status === 'Completed')
      .map(toChapterDto);
    openReader(manga, chapter, 0, completedList.length > 0 ? completedList : [chapter]);
  }

  async function handleToggleFavorite(manga) {
    try {
      const isFav = await invoke('toggle_favorite', { manga: plainSnapshot(manga) });
      if (isFav) {
        favoritesSet.add(manga.id);
        notify(`Added "${manga.title}" to favourites`);
      } else {
        favoritesSet.delete(manga.id);
        notify(`Removed "${manga.title}" from favourites`);
        if (mode === 'favorites') {
          mangas = mangas.filter(m => m.id !== manga.id);
        }
      }
      favoritesSet = new Set(favoritesSet);
    } catch (e) {
      notify('Error toggling favourite: ' + e);
    }
  }

  async function handleDeleteHistory(manga) {
    try {
      await invoke('remove_history', { mangaId: manga.id });
      mangas = mangas.filter(m => m.id !== manga.id);
      notify(`Removed "${manga.title}" from history`);
    } catch (e) {
      notify('Error removing from history: ' + e);
    }
  }

  async function handleSetStatus(manga, status) {
    try {
      await invoke('set_manga_status', { mangaId: manga.id, status, manga: plainSnapshot(manga) });
      manga.user_status = status;
      mangas = [...mangas];
      notify(`Marked "${manga.title}" as ${status === 'COMPLETED' ? 'Completed' : 'Reading'}`);
    } catch (e) {
      notify('Error updating status: ' + e);
    }
  }

  $: filteredMangas = mangas.filter(m => {
    const matchesSearch = !searchQuery || 
      m.title.toLowerCase().includes(searchQuery.toLowerCase()) ||
      (m.author && m.author.toLowerCase().includes(searchQuery.toLowerCase()));

    const isCompleted = m.user_status === 'COMPLETED';
    if (activeFilter === 'READING') {
      return matchesSearch && !isCompleted;
    } else if (activeFilter === 'COMPLETED') {
      return matchesSearch && isCompleted;
    }
    return matchesSearch;
  });

  onMount(async () => {
    loadLibraryData();
    if (mode === 'downloads') {
      unlistenDownloads = await listen('downloads-updated', () => {
        refreshDownloadsOnly();
      });
    }
  });

  onDestroy(() => {
    unlistenDownloads?.();
  });

  $: filteredFeedItems = feedItems.filter(item => {
    if (!searchQuery) return true;
    const q = searchQuery.toLowerCase();
    return (
      item.manga.title?.toLowerCase().includes(q) ||
      item.chapter.title?.toLowerCase().includes(q) ||
      item.manga.source_id?.toLowerCase().includes(q)
    );
  });

  $: groupedFeedSections = groupFeedItemsByDate(filteredFeedItems);
  $: groupedHistorySections = mode === 'history' ? groupHistoryByDate(filteredMangas) : [];

  function formatGroupTime(tsMs) {
    const n = Number(tsMs);
    if (!Number.isFinite(n) || n <= 0) return '';
    return new Date(n).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  }

  $: filteredDownloads = downloadItems.filter(d =>
    !searchQuery ||
    d.manga_title.toLowerCase().includes(searchQuery.toLowerCase()) ||
    d.chapter_title.toLowerCase().includes(searchQuery.toLowerCase())
  );

  $: filteredDownloadGroups = (() => {
    const map = new Map();
    for (const d of filteredDownloads) {
      const key = `${d.source_id || 'LOCAL'}::${d.manga_id || d.manga_title}`;
      let group = map.get(key);
      if (!group) {
        group = {
          key,
          manga_id: d.manga_id,
          source_id: d.source_id,
          manga_title: d.manga_title || 'Downloaded Title',
          cover_url: d.cover_url || null,
          chapters: [],
          completedCount: 0,
          activeCount: 0,
          latestDownloadedAt: 0,
        };
        map.set(key, group);
      }
      if (!group.cover_url && d.cover_url) {
        group.cover_url = d.cover_url;
      }
      if (d.status === 'Completed') {
        group.completedCount += 1;
      } else if (d.status === 'Downloading' || d.status === 'Queued') {
        group.activeCount += 1;
      }
      if ((d.downloaded_at || 0) > group.latestDownloadedAt) {
        group.latestDownloadedAt = d.downloaded_at || 0;
      }
      group.chapters.push(d);
    }

    const groups = Array.from(map.values());
    for (const g of groups) {
      g.chapters.sort((a, b) => {
        const na = extractChapterNum(a);
        const nb = extractChapterNum(b);
        if (na !== nb) return na - nb;
        return (a.downloaded_at || 0) - (b.downloaded_at || 0);
      });
    }
    groups.sort((a, b) => {
      if (a.activeCount !== b.activeCount) return b.activeCount - a.activeCount;
      return b.latestDownloadedAt - a.latestDownloadedAt;
    });
    return groups;
  })();
</script>

<div class="library-view">
  <header class="header">
    <div class="header-left">
      <h1 class="page-title">
        {#if mode === 'favorites'}
          <Heart size={26} class="title-icon fav" fill="currentColor" />
          Favourites
        {:else if mode === 'feed'}
          <Rss size={26} class="title-icon feed" />
          Feed
        {:else if mode === 'downloads'}
          <Download size={26} class="title-icon dl" />
          Downloads
        {:else}
          <History size={26} class="title-icon hist" />
          History
        {/if}
      </h1>
      <span class="count-badge">
        {mode === 'downloads'
          ? filteredDownloadGroups.length
          : mode === 'feed'
          ? filteredFeedItems.length
          : filteredMangas.length} titles
      </span>
    </div>

    <div class="header-right">
      <SearchBar bind:value={searchQuery} placeholder="Filter your shelf..." />
    </div>
  </header>

  {#if mode === 'history' || mode === 'favorites'}
    <div class="filter-bar">
      <button 
        class="chip" 
        class:active={activeFilter === 'ALL'} 
        on:click={() => activeFilter = 'ALL'}
      >
        All Titles
      </button>
      <button 
        class="chip" 
        class:active={activeFilter === 'READING'} 
        on:click={() => activeFilter = 'READING'}
      >
        Reading
      </button>
      <button 
        class="chip" 
        class:active={activeFilter === 'COMPLETED'} 
        on:click={() => activeFilter = 'COMPLETED'}
      >
        Completed
      </button>
    </div>
  {/if}

  <div class="content-area">
    {#if loading}
      <div class="loading-state">
        <div class="spinner"></div>
        <p>Loading shelf...</p>
      </div>
    {:else if mode === 'feed'}
      {#if filteredFeedItems.length === 0}
        <EmptyState
          title="No Updates in Feed"
          description={searchQuery ? 'No matching updates in your feed.' : 'Add manga to your Favourites to receive the newest chapter releases here.'}
          actionLabel="Explore Sources"
          onAction={() => navigate('explore')}
        />
      {:else}
        {#if feedRefreshing}
          <div class="feed-sync-note">Updating latest releases...</div>
        {/if}
        <div class="feed-groups">
          {#each groupedFeedSections as group (group.label)}
            <section class="feed-date-section">
              <h3 class="feed-date-header">{group.label}</h3>
              <div class="feed-list">
                {#each group.items as item (item.manga.id)}
                  {@const coverReferer = item.manga.url || (typeof item.manga.id === 'string' && /^https?:\/\//i.test(item.manga.id) ? item.manga.id : null)}
                  {@const navChapters = item.chapters && item.chapters.length ? item.chapters : [item.chapter]}
                  <div 
                    class="feed-item" 
                    role="button"
                    tabindex="0"
                    on:click={() => openReader(item.manga, item.chapter, 0, navChapters)}
                    on:keydown={(e) => (e.key === 'Enter' || e.key === ' ') && openReader(item.manga, item.chapter, 0, navChapters)}
                  >
                    <div class="feed-thumb-wrap">
                      {#if item.manga.cover_url}
                        <img src={mediaUrl(item.manga.cover_url, coverReferer, 'cover', null, item.manga.id, item.manga.source_id)} alt={item.manga.title} class="feed-thumb" />
                      {:else}
                        <div class="feed-thumb-fallback"><BookOpen size={16} /></div>
                      {/if}
                    </div>
                    <div class="feed-info">
                      <span class="feed-manga-title">{item.manga.title}</span>
                      <div class="feed-chapter-row">
                        <span class="feed-ch-badge">{item.chapter.title || ('Chapter ' + (item.chapter.number ?? 'New'))}</span>
                        <span class="feed-source-tag">{item.manga.source_id}</span>
                      </div>
                    </div>
                    <button class="feed-read-action" type="button">Read</button>
                  </div>
                {/each}
              </div>
            </section>
          {/each}
        </div>
      {/if}
    {:else if mode === 'downloads'}
      {#if filteredDownloadGroups.length === 0}
        <EmptyState
          title="No Downloads"
          description="Download chapters from any manga details page to read them offline."
          actionLabel="Explore Sources"
          onAction={() => navigate('explore')}
        />
      {:else}
        <div class="dl-groups-list">
          {#each filteredDownloadGroups as group (group.key)}
            {@const isCollapsed = collapsedGroups.has(group.key)}
            <section class="dl-manga-card">
              <div class="dl-manga-header">
                <button
                  type="button"
                  class="dl-manga-toggle"
                  on:click={() => toggleGroupCollapsed(group.key)}
                  aria-expanded={!isCollapsed}
                >
                  <div class="dl-manga-cover-wrap">
                    {#if group.cover_url}
                      <img src={mediaUrl(group.cover_url, null, 'cover', null, group.manga_id, group.source_id)} alt={group.manga_title} class="dl-manga-cover" />
                    {:else}
                      <div class="dl-cover-fallback"><BookOpen size={20} /></div>
                    {/if}
                  </div>
                  <div class="dl-manga-meta">
                    <h3 class="dl-manga-title">{group.manga_title}</h3>
                    <div class="dl-manga-badges">
                      <span class="feed-source-tag">{group.source_id.replace(/^[^:]+:/, '')}</span>
                      <span class="dl-count-pill">
                        {group.chapters.length} {group.chapters.length === 1 ? 'chapter' : 'chapters'}
                      </span>
                      {#if group.activeCount > 0}
                        <span class="dl-active-pill">{group.activeCount} downloading</span>
                      {/if}
                    </div>
                  </div>
                  <span class="dl-chevron">
                    {#if isCollapsed}
                      <ChevronRight size={18} />
                    {:else}
                      <ChevronDown size={18} />
                    {/if}
                  </span>
                </button>
                <button
                  type="button"
                  class="dl-icon-btn danger"
                  title="Delete all downloaded chapters for {group.manga_title}"
                  aria-label="Delete all chapters for {group.manga_title}"
                  on:click={() => handleDeleteMangaDownloads(group)}
                >
                  <Trash2 size={15} />
                </button>
              </div>

              {#if !isCollapsed}
                <div class="dl-chapters-list">
                  {#each group.chapters as dl (dl.chapter_id)}
                    <div class="dl-chapter-row">
                      <div class="dl-chapter-info">
                        <span class="dl-chapter-title">{dl.chapter_title}</span>
                        <span class="dl-chapter-sub">
                          {dl.status}{#if dl.total_pages > 0} • {dl.downloaded_pages}/{dl.total_pages} pages{/if}
                        </span>
                        {#if dl.status === 'Downloading' || dl.status === 'Queued'}
                          <div class="dl-progress-track">
                            <div class="dl-progress-fill" style="width: {Math.round(dl.progress * 100)}%"></div>
                          </div>
                        {/if}
                      </div>
                      <div class="dl-actions">
                        {#if dl.status === 'Completed'}
                          <button class="feed-read-action" type="button" on:click={() => handleReadDownloaded(dl, group)}>
                            Read Offline
                          </button>
                          {#if dl.archive_path}
                            <button
                              class="dl-icon-btn danger"
                              type="button"
                              title="Delete chapter archive"
                              aria-label="Delete {dl.chapter_title}"
                              on:click={() => handleDeleteDownload(dl)}
                            >
                              <Trash2 size={15} />
                            </button>
                          {/if}
                        {:else}
                          <button
                            class="dl-icon-btn danger"
                            type="button"
                            title={dl.status.startsWith('Failed') ? 'Dismiss failed download' : 'Cancel download'}
                            aria-label="Remove {dl.chapter_title}"
                            on:click={() => handleCancelDownload(dl.chapter_id)}
                          >
                            <X size={15} />
                          </button>
                        {/if}
                      </div>
                    </div>
                  {/each}
                </div>
              {/if}
            </section>
          {/each}
        </div>
      {/if}
    {:else if mode === 'history'}
      {#if filteredMangas.length === 0}
        <EmptyState
          title="Nothing here yet..."
          description="No reading history yet."
          actionLabel="Explore Manga"
          onAction={() => navigate('explore')}
        />
      {:else}
        <div class="history-groups">
          {#each groupedHistorySections as group (group.label)}
            <section class="feed-date-section">
              <div class="history-group-header">
                <h3 class="feed-date-header">{group.label}</h3>
                {#if group.latestTs > 0}
                  <span class="history-group-time">{formatGroupTime(group.latestTs)}</span>
                {/if}
              </div>
              <CoverGrid
                mangas={group.items}
                {progressMap}
                {favoritesSet}
                onToggleFavorite={handleToggleFavorite}
                onDelete={handleDeleteHistory}
                onSetStatus={handleSetStatus}
                emptyMessage="No reading history yet."
              />
            </section>
          {/each}
        </div>
      {/if}
    {:else}
      <CoverGrid
        mangas={filteredMangas}
        {progressMap}
        {favoritesSet}
        onToggleFavorite={handleToggleFavorite}
        onDelete={null}
        onSetStatus={handleSetStatus}
        emptyMessage={
          mode === 'favorites' 
            ? 'No favourite manga yet. Explore to add some!' 
            : 'No downloaded chapters found.'
        }
      />
    {/if}
  </div>
</div>

<style>
  .library-view {
    flex: 1;
    height: 100vh;
    overflow-y: auto;
    padding: var(--z-space-6) var(--z-space-8);
    background: var(--z-bg);
  }

  .header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--z-space-4);
    margin-bottom: var(--z-space-4);
    flex-wrap: wrap;
  }

  .header-left {
    display: flex;
    align-items: center;
    gap: var(--z-space-3);
    flex-shrink: 0;
  }

  .header-right {
    flex: 1;
    max-width: 360px;
    min-width: 180px;
    display: flex;
    justify-content: flex-end;
  }

  @media (max-width: 680px) {
    .library-view {
      padding: var(--z-space-4);
    }
    .header {
      flex-direction: column;
      align-items: stretch;
      gap: var(--z-space-3);
    }
    .header-right {
      max-width: 100%;
      min-width: 0;
      width: 100%;
    }
  }

  .page-title {
    font-size: var(--z-text-2xl);
    font-weight: 700;
    color: var(--z-text);
    display: flex;
    align-items: center;
    gap: var(--z-space-3);
  }

  :global(.title-icon.fav) {
    color: var(--z-accent);
  }

  :global(.title-icon.feed) {
    color: var(--z-accent);
  }

  :global(.title-icon.dl) {
    color: var(--z-accent);
  }

  :global(.title-icon.hist) {
    color: var(--z-accent);
  }

  /* FEED VIEW STYLING */
  .feed-sync-note {
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
    padding-top: var(--z-space-3);
  }

  .feed-groups {
    display: flex;
    flex-direction: column;
    gap: var(--z-space-5);
    width: 100%;
    max-width: 820px;
    padding: var(--z-space-4) 0;
  }

  .feed-date-section {
    display: flex;
    flex-direction: column;
    gap: var(--z-space-2);
  }

  .history-groups {
    display: flex;
    flex-direction: column;
    gap: var(--z-space-5);
    width: 100%;
    padding-top: var(--z-space-2);
  }

  .history-group-header {
    display: flex;
    align-items: baseline;
    gap: var(--z-space-2);
  }

  .history-group-time {
    font-size: 11px;
    color: var(--z-text-muted);
    opacity: 0.75;
  }

  .feed-date-header {
    font-size: var(--z-text-xs);
    font-weight: 700;
    color: var(--z-text-muted);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    padding: 0 2px;
  }

  .feed-list {
    display: flex;
    flex-direction: column;
    gap: var(--z-space-3);
    width: 100%;
  }

  .feed-item {
    display: flex;
    align-items: center;
    gap: var(--z-space-4);
    background: var(--z-surface);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-md);
    padding: 8px 14px;
    cursor: pointer;
    transition: background var(--z-duration-fast) var(--z-ease-out), border-color var(--z-duration-fast) var(--z-ease-out);
  }

  .feed-item:hover {
    background: var(--z-surface-raised);
    border-color: var(--z-accent);
  }

  .feed-thumb-wrap {
    width: 44px;
    height: 58px;
    border-radius: var(--z-radius-sm);
    overflow: hidden;
    background: var(--z-surface-raised);
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .feed-thumb {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .feed-thumb-fallback {
    color: var(--z-text-muted);
  }

  .feed-info {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .feed-manga-title {
    font-size: var(--z-text-sm);
    font-weight: 600;
    color: var(--z-text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .feed-chapter-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .feed-ch-badge {
    font-size: var(--z-text-xs);
    font-weight: 600;
    color: var(--z-accent);
    background: var(--z-accent-muted);
    padding: 2px 8px;
    border-radius: 9999px;
  }

  .feed-source-tag {
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
    text-transform: uppercase;
  }

  .feed-read-action {
    padding: 6px 14px;
    background: var(--z-accent);
    color: var(--z-accent-fg, #ffffff);
    font-size: var(--z-text-xs);
    font-weight: 600;
    border-radius: var(--z-radius-full);
    flex-shrink: 0;
    border: none;
    cursor: pointer;
  }

  .count-badge {
    background: var(--z-surface-raised);
    padding: 3px 10px;
    border-radius: var(--z-radius-full);
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
    font-weight: 600;
  }

  .filter-bar {
    display: flex;
    align-items: center;
    gap: var(--z-space-2);
    margin-bottom: var(--z-space-4);
    border-bottom: 1px solid var(--z-border);
    padding-bottom: var(--z-space-3);
  }

  .chip {
    padding: 6px 14px;
    border-radius: var(--z-radius-full);
    font-size: var(--z-text-sm);
    color: var(--z-text-muted);
    background: var(--z-surface-raised);
    transition: all var(--z-duration-fast) var(--z-ease-out);
    font-weight: 500;
  }

  .chip:hover {
    color: var(--z-text);
    background: var(--z-border-hover);
  }

  .chip.active {
    background: var(--z-accent);
    color: var(--z-accent-fg, #ffffff);
    font-weight: 600;
  }

  .content-area {
    min-height: 400px;
  }

  .loading-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    height: 300px;
    gap: var(--z-space-3);
    color: var(--z-text-muted);
  }

  .spinner {
    width: 32px;
    height: 32px;
    border: 3px solid var(--z-border);
    border-top-color: var(--z-accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  .dl-progress-track {
    width: 100%;
    height: 4px;
    border-radius: 9999px;
    background: var(--z-surface-raised);
    overflow: hidden;
    margin-top: 4px;
  }

  .dl-progress-fill {
    height: 100%;
    background: var(--z-accent);
    transition: width 0.2s ease;
  }

  .dl-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .dl-icon-btn {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    background: var(--z-surface-raised);
    color: var(--z-text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition: all 0.15s ease;
  }

  .dl-icon-btn.danger:hover {
    background: rgba(239, 68, 68, 0.2);
    color: #ef4444;
  }

  .dl-groups-list {
    display: flex;
    flex-direction: column;
    gap: var(--z-space-4);
    width: 100%;
    max-width: 880px;
    padding: var(--z-space-2) 0 var(--z-space-8);
  }

  .dl-manga-card {
    background: var(--z-surface);
    border: 1px solid var(--z-border);
    border-radius: var(--z-radius-lg);
    overflow: hidden;
  }

  .dl-manga-header {
    display: flex;
    align-items: center;
    gap: var(--z-space-3);
    padding: 12px 16px;
    background: var(--z-surface-raised);
  }

  .dl-manga-toggle {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--z-space-4);
    text-align: left;
  }

  .dl-manga-cover-wrap {
    width: 54px;
    height: 76px;
    border-radius: var(--z-radius-sm);
    overflow: hidden;
    background: var(--z-surface);
    border: 1px solid var(--z-border);
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .dl-manga-cover {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .dl-cover-fallback {
    color: var(--z-text-muted);
  }

  .dl-manga-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .dl-manga-title {
    font-size: var(--z-text-base);
    font-weight: 700;
    color: var(--z-text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .dl-manga-badges {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .dl-count-pill {
    font-size: var(--z-text-xs);
    font-weight: 600;
    color: var(--z-accent);
    background: var(--z-accent-muted);
    padding: 2px 9px;
    border-radius: 9999px;
  }

  .dl-active-pill {
    font-size: var(--z-text-xs);
    font-weight: 600;
    color: #f59e0b;
    background: rgba(245, 158, 11, 0.14);
    padding: 2px 9px;
    border-radius: 9999px;
  }

  .dl-chevron {
    color: var(--z-text-muted);
    display: flex;
    align-items: center;
    flex-shrink: 0;
  }

  .dl-chapters-list {
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--z-border);
  }

  .dl-chapter-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--z-space-3);
    padding: 10px 16px;
    border-bottom: 1px solid var(--z-border);
    transition: background var(--z-duration-fast) var(--z-ease-out);
  }

  .dl-chapter-row:last-child {
    border-bottom: none;
  }

  .dl-chapter-row:hover {
    background: rgba(255, 255, 255, 0.02);
  }

  .dl-chapter-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .dl-chapter-title {
    font-size: var(--z-text-sm);
    font-weight: 600;
    color: var(--z-text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .dl-chapter-sub {
    font-size: var(--z-text-xs);
    color: var(--z-text-muted);
  }
</style>
