import { invoke, convertFileSrc } from '@tauri-apps/api/core';
import { pushNavHistory, popNavHistory, toChronologicalChapters, pickNewestChapter } from '../utils/readerNav.js';
import { resolveDisplayTheme, resolvePaletteAccent } from '../utils/theme.js';

export { toChronologicalChapters };

export function plainSnapshot(obj) {
  if (obj === null || obj === undefined || typeof obj !== 'object') return obj;
  try {
    return $state.snapshot(obj);
  } catch (_) {
    return JSON.parse(JSON.stringify(obj));
  }
}

export function mediaUrl(rawUrl, referer = null, kind = 'page', headers = null, mangaId = null, sourceId = null) {
  if (!rawUrl || typeof rawUrl !== 'string') return '';
  const trimmed = rawUrl.trim();
  if (
    !trimmed ||
    trimmed.startsWith('data:') ||
    trimmed.startsWith('blob:') ||
    trimmed.startsWith('zibra-media:') ||
    trimmed.startsWith('http://zibra-media.localhost') ||
    trimmed.startsWith('https://zibra-media.localhost') ||
    trimmed.startsWith('/logo') ||
    trimmed.startsWith('/chibi')
  ) {
    return trimmed;
  }
  const payloadObj = { u: trimmed, r: referer || null, k: kind };
  if (mangaId) {
    payloadObj.m = mangaId;
  }
  if (sourceId) {
    payloadObj.s = sourceId;
  }
  if (headers && typeof headers === 'object' && Object.keys(headers).length > 0) {
    payloadObj.h = headers;
  }
  const bytes = new TextEncoder().encode(JSON.stringify(payloadObj));
  let bin = '';
  for (let i = 0; i < bytes.length; i++) {
    bin += String.fromCharCode(bytes[i]);
  }
  const b64url = btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
  return convertFileSrc(b64url, 'zibra-media');
}

export const appState = $state({
  currentScreen: 'history',
  historyStack: [],
  railExpanded: false,
  settings: null,
  activeManga: null,
  activeChapter: null,
  activeChapters: [],
  initialPageIndex: 0,
  selectedSourceId: 'MANGADEX',
  exploreState: null,
  exploreResetSeq: 0,
  sfwOnly: import.meta.env.VITE_SFW_ONLY === '1',
  notification: null,
});

export function notify(message, duration = 3000) {
  appState.notification = message;
  setTimeout(() => {
    if (appState.notification === message) {
      appState.notification = null;
    }
  }, duration);
}

export function navigate(screen, opts = {}) {
  const isDetailFlow = screen === 'details' || screen === 'reader';
  if (opts.resetExplore || !isDetailFlow) {
    appState.exploreState = null;
  }
  if (opts.resetExplore && appState.currentScreen === screen) {
    appState.exploreResetSeq += 1;
    return;
  }
  const next = pushNavHistory(appState.historyStack, appState.currentScreen, screen);
  appState.historyStack = next.stack;
  appState.currentScreen = next.currentScreen;
}

export function openManga(manga) {
  appState.activeManga = manga;
  navigate('details');
}

export function openReader(manga, chapter, page = 0, chapters = null) {
  appState.activeManga = manga;
  appState.activeChapter = chapter;
  appState.activeChapters = Array.isArray(chapters) ? chapters : [];
  appState.initialPageIndex = page;
  navigate('reader');
}

export function goBack() {
  const next = popNavHistory(appState.historyStack, appState.currentScreen, Boolean(appState.activeManga));
  appState.historyStack = next.stack;
  appState.currentScreen = next.currentScreen;
}

export async function loadSettings() {
  try {
    const [s, sfwOnly] = await Promise.all([
      invoke('get_settings'),
      invoke('is_sfw_only').catch(() => import.meta.env.VITE_SFW_ONLY === '1'),
    ]);
    appState.sfwOnly = Boolean(sfwOnly) || import.meta.env.VITE_SFW_ONLY === '1';
    appState.settings = s;
    applyTheme(s);
    return s;
  } catch (e) {
    console.error('Failed to load settings:', e);
  }
}

export async function updateSettings(newSettings) {
  const clean = plainSnapshot(newSettings);
  if (clean && typeof clean === 'object') {
    delete clean.custom_source_cookies;
    delete clean.custom_source_user_agents;
  }
  try {
    const saved = await invoke('save_settings', { settings: clean });
    const next = saved && typeof saved === 'object' ? saved : clean;
    appState.settings = next;
    applyTheme(next);
    return true;
  } catch (e) {
    console.error('Failed to save settings:', e);
    notify('Failed to save settings: ' + e);
    return false;
  }
}

let pinQueue = Promise.resolve();

export function toggleSourcePin(sourceId) {
  const op = pinQueue.then(async () => {
    if (!appState.settings) {
      await loadSettings();
    }
    const prevIds = Array.isArray(appState.settings?.pinned_source_ids)
      ? [...appState.settings.pinned_source_ids]
      : [];
    const exists = prevIds.includes(sourceId);
    const optimisticIds = exists
      ? prevIds.filter(id => id !== sourceId)
      : [...prevIds, sourceId];
    if (appState.settings) {
      appState.settings = { ...plainSnapshot(appState.settings), pinned_source_ids: optimisticIds };
    }
    try {
      const nextIds = await invoke('toggle_source_pin', { sourceId });
      if (appState.settings) {
        appState.settings = { ...plainSnapshot(appState.settings), pinned_source_ids: nextIds };
      }
      return nextIds;
    } catch (e) {
      if (appState.settings) {
        appState.settings = { ...plainSnapshot(appState.settings), pinned_source_ids: prevIds };
      }
      notify('Failed to save pinned sources: ' + e);
      return null;
    }
  });
  pinQueue = op.catch(() => {});
  return op;
}

let systemThemeListenerRegistered = false;

export function applyTheme(settings) {
  if (!settings) return;
  const root = document.documentElement;
  const rawTheme = String(settings.theme || 'dark').toLowerCase();
  const prefersDark = typeof window !== 'undefined'
    && Boolean(window.matchMedia?.('(prefers-color-scheme: dark)').matches);
  const theme = resolveDisplayTheme(settings, prefersDark);

  if (rawTheme === 'auto' && typeof window !== 'undefined' && window.matchMedia && !systemThemeListenerRegistered) {
    systemThemeListenerRegistered = true;
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
      if (appState.settings) applyTheme(appState.settings);
    });
  }

  root.setAttribute('data-theme', theme);
  const rawMotion = String(settings.animation_level || 'smooth').toLowerCase();
  const motion = rawMotion === 'full' ? 'smooth' : rawMotion;
  root.setAttribute('data-motion', motion);

  const { key: themeKey, pal, hex, fg: accentFg } = resolvePaletteAccent(settings.color_theme, theme);
  root.setAttribute('data-accent', themeKey);
  root.style.setProperty('--z-accent', hex);
  root.style.setProperty('--z-accent-fg', accentFg);
  root.style.setProperty('--z-accent-glow', hex + '55');
  root.style.setProperty('--z-accent-muted', hex + '24');

  if (theme === 'light') {
    root.style.setProperty('--z-bg', pal.lightBg);
    root.style.setProperty('--z-surface', pal.lightSurface);
    root.style.setProperty('--z-surface-raised', pal.lightRaised);
    root.style.setProperty('--z-surface-hover', pal.lightRaised);
    root.style.setProperty('--z-surface-variant', pal.lightRaised);
    root.style.setProperty('--z-surface-overlay', 'rgba(255, 255, 255, 0.92)');
    root.style.setProperty('--z-reader-bg', pal.lightBg);
  } else if (theme === 'amoled') {
    root.style.setProperty('--z-bg', '#000000');
    root.style.setProperty('--z-surface', '#07080a');
    root.style.setProperty('--z-surface-raised', '#111318');
    root.style.setProperty('--z-surface-hover', '#171920');
    root.style.setProperty('--z-surface-variant', '#111318');
    root.style.setProperty('--z-surface-overlay', 'rgba(0, 0, 0, 0.92)');
    root.style.setProperty('--z-reader-bg', '#000000');
  } else {
    root.style.setProperty('--z-bg', pal.darkBg);
    root.style.setProperty('--z-surface', pal.darkSurface);
    root.style.setProperty('--z-surface-raised', pal.darkRaised);
    root.style.setProperty('--z-surface-hover', pal.darkRaised);
    root.style.setProperty('--z-surface-variant', pal.darkRaised);
    root.style.setProperty('--z-surface-overlay', pal.darkBg + 'e6');
    root.style.setProperty('--z-reader-bg', pal.darkBg);
  }
}

// === FEED SYNC (shared by startup auto-reload and Feed manual Reload) ===

export const FEED_CACHE_RETENTION_MS = 30 * 86_400_000;

let inFlightFeedSync = null;
let feedSyncActive = false;

export function isFeedSyncing() {
  return feedSyncActive;
}

export function cacheEntryToFeedItem(entry) {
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

export function mergeFeedItems(cachedItems, liveItems) {
  const byManga = new Map();
  for (const item of cachedItems || []) {
    if (item?.manga?.id) byManga.set(item.manga.id, item);
  }
  for (const item of liveItems || []) {
    if (item?.manga?.id) byManga.set(item.manga.id, item);
  }
  return Array.from(byManga.values());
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

function normalizeChapterUploadDate(chapter) {
  const ts = Number(chapter?.upload_date);
  return Number.isFinite(ts) && ts > 0 ? { ...chapter, upload_date: ts } : { ...chapter, upload_date: null };
}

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

export function syncFeed({ forceRefresh = true, notifyOnNew = false } = {}) {
  if (inFlightFeedSync) return inFlightFeedSync;

  feedSyncActive = true;
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new CustomEvent('zibra-feed-sync', { detail: { syncing: true } }));
  }

  inFlightFeedSync = (async () => {
    try {
      const [favsRaw, cachedRaw] = await Promise.all([
        invoke('get_favorites').catch(() => []),
        invoke('get_cached_feed').catch(() => []),
      ]);
      const favs = Array.isArray(favsRaw) ? favsRaw : [];
      const cachedItems = Array.isArray(cachedRaw) ? cachedRaw.map(cacheEntryToFeedItem) : [];
      if (favs.length === 0) {
        if (typeof window !== 'undefined') {
          window.dispatchEvent(
            new CustomEvent('zibra-feed-updated', {
              detail: { items: [], newCount: 0, failedCount: 0 },
            })
          );
        }
        return { items: [], newCount: 0, failedCount: 0 };
      }

      const existingByManga = new Map(cachedItems.map((item) => [item.manga.id, item]));
      const nowMs = Date.now();
      const cutoffMs = nowMs - FEED_CACHE_RETENTION_MS;
      let failedCount = 0;

      const liveItems = await mapConcurrent(favs, 4, async (m) => {
        try {
          const res = await invoke('get_chapters', {
            sourceId: m.source_id,
            manga: plainSnapshot(m),
            forceRefresh,
          });
          const chs = Array.isArray(res) ? res : (res?.chapters || []);
          if (chs && chs.length > 0) {
            const picked = pickNewestChapter(chs);
            if (!picked) return null;
            const newest = normalizeChapterUploadDate(picked);
            return { manga: m, chapter: newest, chapters: chs, cachedAt: nowMs };
          }
        } catch (e) {
          failedCount += 1;
          console.warn('Feed sync failed for', m.source_id, m.title, e);
        }
        return null;
      });

      // Only persist and count chapters inside the 30-day Feed window so toast
      // counts strictly match what SQLite keeps and the UI displays.
      const freshItems = liveItems.filter((item) => {
        const effectiveTs = Number(item.chapter?.upload_date) > 0 ? Number(item.chapter.upload_date) : nowMs;
        return effectiveTs >= cutoffMs;
      });

      let newCount = 0;
      for (const item of freshItems) {
        const prev = existingByManga.get(item.manga.id);
        if (!prev || prev.chapter?.id !== item.chapter?.id) {
          newCount += 1;
        }
      }

      if (freshItems.length > 0) {
        const entries = freshItems.map((item) => buildFeedCacheEntry(item.manga, item.chapter, nowMs));
        await invoke('save_feed_cache', { entries }).catch((e) => {
          console.warn('save_feed_cache failed:', e);
        });
      }

      const persistedRaw = await invoke('get_cached_feed').catch(() => null);
      const liveByManga = new Map(freshItems.map((item) => [item.manga.id, item]));
      const items = Array.isArray(persistedRaw)
        ? persistedRaw.map((entry) => {
            const base = cacheEntryToFeedItem(entry);
            const live = liveByManga.get(base.manga.id);
            return live ? { ...base, chapters: live.chapters } : base;
          })
        : mergeFeedItems(cachedItems, freshItems);

      if (typeof window !== 'undefined') {
        window.dispatchEvent(
          new CustomEvent('zibra-feed-updated', {
            detail: { items, newCount, failedCount },
          })
        );
      }

      if (notifyOnNew && newCount > 0) {
        notify(`${newCount} new chapter${newCount === 1 ? '' : 's'} in Feed`);
      }

      return { items, newCount, failedCount };
    } finally {
      feedSyncActive = false;
      inFlightFeedSync = null;
      if (typeof window !== 'undefined') {
        window.dispatchEvent(new CustomEvent('zibra-feed-sync', { detail: { syncing: false } }));
      }
    }
  })();

  return inFlightFeedSync;
}
