// Pure navigation, chapter ordering, and sequential preloading helpers.

export function pushNavHistory(stack, currentScreen, nextScreen, maxLen = 50) {
  if (currentScreen === nextScreen) {
    return { stack, currentScreen };
  }
  const next = [...stack, currentScreen];
  if (next.length > maxLen) {
    next.splice(0, next.length - maxLen);
  }
  return { stack: next, currentScreen: nextScreen };
}

export function popNavHistory(stack, currentScreen, hasActiveManga = false) {
  if (stack.length > 0) {
    const next = stack.slice(0, -1);
    return { stack: next, currentScreen: stack[stack.length - 1] };
  }
  if (currentScreen === 'reader' && hasActiveManga) {
    return { stack: [], currentScreen: 'details' };
  }
  return { stack: [], currentScreen: 'history' };
}

export function extractChapterNumber(chapter) {
  if (!chapter) return null;
  if (typeof chapter.number === 'number' && Number.isFinite(chapter.number)) {
    return chapter.number;
  }
  const title = String(chapter.title || '');
  const match =
    title.match(/(?:ch(?:apter)?\.?\s*|#)(\d+(?:\.\d+)?)/i) ||
    title.match(/(\d+(?:\.\d+)?)/);
  return match ? parseFloat(match[1]) : null;
}

export function toChronologicalChapters(rawChapters) {
  if (!Array.isArray(rawChapters) || rawChapters.length <= 1) {
    return rawChapters ? [...rawChapters] : [];
  }
  let firstNum = null;
  let lastNum = null;
  for (let i = 0; i < rawChapters.length; i++) {
    const n = extractChapterNumber(rawChapters[i]);
    if (n !== null) {
      firstNum = n;
      break;
    }
  }
  for (let i = rawChapters.length - 1; i >= 0; i--) {
    const n = extractChapterNumber(rawChapters[i]);
    if (n !== null) {
      lastNum = n;
      break;
    }
  }
  if (firstNum !== null && lastNum !== null && firstNum < lastNum) {
    return [...rawChapters];
  }
  return [...rawChapters].reverse();
}

/**
 * Picks the newest chapter from any list (ordered or unordered):
 * 1) Highest positive upload_date (tie-break by highest chapter number)
 * 2) Highest numeric chapter number when no chapters have upload_date
 * 3) Last element in chronological order as final fallback
 */
export function pickNewestChapter(rawChapters) {
  if (!Array.isArray(rawChapters) || rawChapters.length === 0) return null;
  if (rawChapters.length === 1) return rawChapters[0];

  const hasAnyDate = rawChapters.some((ch) => Number(ch?.upload_date) > 0);
  if (hasAnyDate) {
    let best = rawChapters[0];
    for (let i = 1; i < rawChapters.length; i++) {
      const cand = rawChapters[i];
      const bd = Number(best?.upload_date) > 0 ? Number(best.upload_date) : -1;
      const cd = Number(cand?.upload_date) > 0 ? Number(cand.upload_date) : -1;
      if (cd > bd) {
        best = cand;
      } else if (cd === bd) {
        const bn = extractChapterNumber(best) ?? -Infinity;
        const cn = extractChapterNumber(cand) ?? -Infinity;
        if (cn > bn) best = cand;
      }
    }
    return best;
  }

  let bestNum = null;
  let best = null;
  for (const ch of rawChapters) {
    const n = extractChapterNumber(ch);
    if (n !== null && (bestNum === null || n > bestNum)) {
      bestNum = n;
      best = ch;
    }
  }
  if (best) return best;

  const chrono = toChronologicalChapters(rawChapters);
  return chrono[chrono.length - 1] || rawChapters[0];
}

export function clampZoom(value, min = 50, max = 250) {
  return Math.max(min, Math.min(max, Math.round(value)));
}

export function needsNextChapterFetch(totalLoadedPages, currentGlobalIdx, preloadAhead = 3, hasMoreChapters = false) {
  if (!hasMoreChapters || totalLoadedPages <= 0) return false;
  return totalLoadedPages - 1 - currentGlobalIdx < preloadAhead;
}

/**
 * Returns the next page index in [currentGlobalIdx .. currentGlobalIdx + preloadAhead]
 * that should start loading so pages always load sequentially starting from currentGlobalIdx.
 * Returns null if a page in the active window is already loading or all window pages are settled.
 */
export function getNextSequentialPageToLoad(flatPages, pageStates, currentGlobalIdx, preloadAhead = 3) {
  if (!flatPages || flatPages.length === 0) return null;
  const start = Math.max(0, Math.min(flatPages.length - 1, currentGlobalIdx));
  const end = Math.min(flatPages.length - 1, start + preloadAhead);

  for (let i = start; i <= end; i++) {
    const state = pageStates[flatPages[i].key];
    if (state === 'loading') {
      return null;
    }
    if (!state || state === 'idle') {
      return i;
    }
  }
  return null;
}

export function alignDoubleSpreadIndex(currentGlobalIdx, pageIdxInChapter, coverOffset = true) {
  if (pageIdxInChapter <= 0) return Math.max(0, currentGlobalIdx - Math.max(0, pageIdxInChapter));
  const aligned = coverOffset
    ? (pageIdxInChapter % 2 === 1 ? pageIdxInChapter : pageIdxInChapter - 1)
    : (pageIdxInChapter % 2 === 0 ? pageIdxInChapter : pageIdxInChapter - 1);
  return Math.max(0, currentGlobalIdx - (pageIdxInChapter - aligned));
}

/**
 * Computes the next or previous global page index in Double Spread mode.
 * Returns `flatPages.length` when stepping forward past the last spread of loaded chapters.
 */
export function computeDoubleNavStep(flatPages, currentGlobalIdx, dir, coverOffset = true) {
  if (!Array.isArray(flatPages) || flatPages.length === 0) return 0;
  const clamped = Math.max(0, Math.min(flatPages.length - 1, currentGlobalIdx));
  const active = flatPages[clamped];
  const chIdx = active.pageIdx ?? 0;
  const chTotal = active.chapterTotalPages ?? 1;
  const blockStart = clamped - chIdx;
  const blockEnd = blockStart + chTotal - 1;

  if (dir > 0) {
    if (coverOffset && chIdx === 0) {
      return blockStart + 1 <= blockEnd ? blockStart + 1 : blockEnd + 1;
    }
    const baseInCh = coverOffset
      ? (chIdx % 2 === 1 ? chIdx : chIdx - 1)
      : (chIdx % 2 === 0 ? chIdx : chIdx - 1);
    const candidate = blockStart + baseInCh + 2;
    return candidate <= blockEnd ? candidate : blockEnd + 1;
  }

  if (chIdx === 0 || (!coverOffset && chIdx <= 1)) {
    if (blockStart <= 0) return 0;
    const prevLast = flatPages[blockStart - 1];
    return alignDoubleSpreadIndex(blockStart - 1, prevLast.pageIdx ?? 0, coverOffset);
  }
  if (coverOffset && chIdx <= 2) {
    return blockStart;
  }
  const baseInCh = coverOffset
    ? (chIdx % 2 === 1 ? chIdx : chIdx - 1)
    : (chIdx % 2 === 0 ? chIdx : chIdx - 1);
  const minInCh = coverOffset ? 1 : 0;
  return blockStart + Math.max(minInCh, baseInCh - 2);
}

/**
 * Scales a single page to use maximum available viewport space while preserving proportions.
 * Ultra-tall vertical webtoon strips (h/w > 2.2) scale by readable width instead of squeezing height to 100vh.
 */
export function computeSinglePageSize(dim, viewportWidth, viewportHeight, zoomPercent = 100, fitMode = 'screen') {
  if (!dim || !(dim.width > 0) || !(dim.height > 0)) return null;
  const vw = Math.max(320, viewportWidth || 1200);
  const vh = Math.max(240, viewportHeight || 800);
  const z = Math.max(0.5, Math.min(2.5, (zoomPercent || 100) / 100));
  const isUltraTall = dim.height / dim.width > 2.2;

  if (fitMode === 'width') {
    const w = Math.round(vw * z);
    const h = Math.round(w * (dim.height / dim.width));
    return { width: w, height: h };
  }
  if (isUltraTall) {
    const targetW = Math.min(vw * 0.96, 920) * z;
    return {
      width: Math.round(targetW),
      height: Math.round(targetW * (dim.height / dim.width)),
    };
  }
  const scale = Math.min(vw / dim.width, vh / dim.height) * z;
  return {
    width: Math.round(dim.width * scale),
    height: Math.round(dim.height * scale),
  };
}

/**
 * Normalizes a 1- or 2-page spread to a shared height filling the viewport edge-to-edge cleanly.
 */
export function computeDoubleSpreadSizes(entries, dimsMap, viewportWidth, viewportHeight, zoomPercent = 100, gap = 2) {
  const out = {};
  if (!Array.isArray(entries) || entries.length === 0) return out;
  if (entries.length === 1) {
    const item = entries[0];
    const sz = computeSinglePageSize(dimsMap?.[item.key], viewportWidth, viewportHeight, zoomPercent, 'screen');
    if (sz) out[item.key] = sz;
    return out;
  }

  const d1 = dimsMap?.[entries[0].key];
  const d2 = dimsMap?.[entries[1].key];
  if (!d1 || !d2 || !(d1.width > 0) || !(d1.height > 0) || !(d2.width > 0) || !(d2.height > 0)) {
    for (const entry of entries) {
      const sz = computeSinglePageSize(dimsMap?.[entry.key], Math.max(320, (viewportWidth - gap) / 2), viewportHeight, zoomPercent, 'screen');
      if (sz) out[entry.key] = sz;
    }
    return out;
  }

  const vw = Math.max(320, viewportWidth || 1200);
  const vh = Math.max(240, viewportHeight || 800);
  const z = Math.max(0.5, Math.min(2.5, (zoomPercent || 100) / 100));
  const r1 = d1.width / d1.height;
  const r2 = d2.width / d2.height;
  const combinedRatio = r1 + r2;
  const maxHByWidth = Math.max(160, vw - gap) / combinedRatio;
  const capH = combinedRatio < 0.9 ? Math.max(vh, vw * 1.15) : vh;
  const targetH = Math.min(capH, maxHByWidth) * z;

  out[entries[0].key] = { width: Math.round(targetH * r1), height: Math.round(targetH) };
  out[entries[1].key] = { width: Math.round(targetH * r2), height: Math.round(targetH) };
  return out;
}

/**
 * Shrinks cover width smoothly down to `minRatio` (60%) of `maxCardWidth`
 * before reducing columns, keeping rows edge-to-edge without right-side gaps.
 */
export function computeCoverGridColumns(
  containerWidth,
  currentCols = 0,
  { maxCardWidth = 190, minRatio = 0.6, gap = 20 } = {}
) {
  const width = Math.max(0, Number(containerWidth) || 0);
  if (width <= 0) return Math.max(1, currentCols || 1);
  const minCardWidth = maxCardWidth * minRatio;
  const maxColsForMin = Math.max(1, Math.floor((width + gap) / (minCardWidth + gap)));
  const minColsForMax = Math.max(1, Math.ceil((width + gap) / (maxCardWidth + gap)));

  let cols = currentCols > 0 ? currentCols : minColsForMax;
  if (cols < minColsForMax) {
    cols = minColsForMax;
  } else if (cols > maxColsForMin) {
    cols = maxColsForMin;
  }
  return Math.max(1, cols);
}

/**
 * Formats a chapter upload timestamp (ms) into Today, Yesterday, dd.mm, or Unknown.
 */
export function formatFeedDateGroup(timestampMs, nowMs = Date.now()) {
  const ts = Number(timestampMs);
  if (!Number.isFinite(ts) || ts <= 0) return 'Unknown';
  const target = new Date(ts);
  const now = new Date(nowMs);
  const targetDay = new Date(target.getFullYear(), target.getMonth(), target.getDate()).getTime();
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const diffDays = Math.round((today - targetDay) / 86_400_000);
  if (diffDays <= 0) return 'Today';
  if (diffDays === 1) return 'Yesterday';
  const dd = String(target.getDate()).padStart(2, '0');
  const mm = String(target.getMonth() + 1).padStart(2, '0');
  return `${dd}.${mm}`;
}

/**
 * Sorts feed items newest-first by chapter upload date and groups under date headers.
 */
export function groupFeedItemsByDate(items, nowMs = Date.now()) {
  if (!Array.isArray(items) || items.length === 0) return [];
  const sorted = [...items].sort((a, b) => {
    const da = Number(a?.chapter?.upload_date) || 0;
    const db = Number(b?.chapter?.upload_date) || 0;
    if (db !== da) return db - da;
    return (Number(b?.cachedAt) || 0) - (Number(a?.cachedAt) || 0);
  });

  const groups = [];
  const byLabel = new Map();
  for (const item of sorted) {
    const label = formatFeedDateGroup(item?.chapter?.upload_date, nowMs);
    let group = byLabel.get(label);
    if (!group) {
      group = { label, items: [] };
      byLabel.set(label, group);
      groups.push(group);
    }
    group.items.push(item);
  }
  return groups;
}

/**
 * Groups history entries newest-first by `last_read_at` (Today, Yesterday, dd.mm).
 * Entries that were only opened without reading go under 'Opened'.
 */
export function groupHistoryByDate(items, nowMs = Date.now()) {
  if (!Array.isArray(items) || items.length === 0) return [];
  const sorted = [...items].sort((a, b) => {
    const ra = Number(a?.last_read_at) || 0;
    const rb = Number(b?.last_read_at) || 0;
    if (rb !== ra) return rb - ra;
    return (Number(b?.last_accessed) || 0) - (Number(a?.last_accessed) || 0);
  });

  const groups = [];
  const byLabel = new Map();
  for (const item of sorted) {
    const readTs = Number(item?.last_read_at) || 0;
    const label = readTs > 0 ? formatFeedDateGroup(readTs, nowMs) : 'Opened';
    let group = byLabel.get(label);
    if (!group) {
      group = { label, items: [], latestTs: readTs || Number(item?.last_accessed) || 0 };
      byLabel.set(label, group);
      groups.push(group);
    }
    group.items.push(item);
  }
  return groups;
}

/**
 * Computes overall manga completion ratio (0..1), dropping below 1.0 whenever unread chapters exist.
 */
export function computeMangaProgressRatio(summary) {
  if (!summary) return 0;
  const total = Math.max(0, Number(summary.cached_chapter_count) || 0);
  const read = Math.max(0, Number(summary.read_chapters) || 0);
  const totalPages = Number(summary.total_pages) || 0;
  const pageRatio = totalPages > 0 ? Math.min(1, ((Number(summary.page_index) || 0) + 1) / totalPages) : 0;

  if (total > 0 && read > 0) {
    if (read < total) {
      return Math.max(0.01, Math.min(0.99, read / total));
    }
    if (total === 1 && totalPages > 0) {
      return pageRatio;
    }
    if (totalPages > 0 && (Number(summary.page_index) || 0) + 1 < totalPages) {
      return Math.max(0.01, Math.min(0.99, (total - 1 + pageRatio) / total));
    }
    return 1;
  }
  return pageRatio;
}

/**
 * Computes visible slice bounds for a fixed-height virtualized chapter list.
 */
export function computeVirtualWindow(totalCount, scrollTop, viewportHeight, itemHeight = 56, overscan = 10) {
  const count = Math.max(0, Number(totalCount) || 0);
  const rowH = Math.max(24, Number(itemHeight) || 56);
  const totalHeight = count * rowH;
  if (count === 0) {
    return { startIndex: 0, endIndex: 0, offsetTop: 0, totalHeight: 0 };
  }
  const top = Math.max(0, Number(scrollTop) || 0);
  const vp = Math.max(rowH * 4, Number(viewportHeight) || 640);
  const firstVisible = Math.floor(top / rowH);
  const visibleCount = Math.ceil(vp / rowH);
  const startIndex = Math.max(0, Math.min(count - 1, firstVisible - overscan));
  const endIndex = Math.min(count, firstVisible + visibleCount + overscan);
  return {
    startIndex,
    endIndex,
    offsetTop: startIndex * rowH,
    totalHeight,
  };
}

/**
 * Finds the best matching chapter index by exact/nearest chapter number or title substring.
 */
export function findChapterJumpIndex(chapters, rawQuery) {
  if (!Array.isArray(chapters) || chapters.length === 0) return -1;
  const q = String(rawQuery || '').trim();
  if (!q) return -1;
  const numMatch = q.match(/^(?:(?:ch(?:apter)?|ep(?:isode)?|فصل)\.?\s*)?(\d+(?:\.\d+)?)$/i);
  if (numMatch) {
    const target = Number(numMatch[1]);
    const exact = chapters.findIndex((c) => Number(c?.number) === target);
    if (exact >= 0) return exact;
    let bestIdx = -1;
    let bestDist = Infinity;
    for (let i = 0; i < chapters.length; i++) {
      const n = Number(chapters[i]?.number);
      if (Number.isFinite(n)) {
        const dist = Math.abs(n - target);
        if (dist < bestDist) {
          bestDist = dist;
          bestIdx = i;
        }
      }
    }
    if (bestIdx >= 0) return bestIdx;
  }
  const lower = q.toLowerCase();
  const exactTitle = chapters.findIndex((c) => String(c?.title || '').trim().toLowerCase() === lower);
  if (exactTitle >= 0) return exactTitle;
  return chapters.findIndex((c) => String(c?.title || '').toLowerCase().includes(lower));
}
