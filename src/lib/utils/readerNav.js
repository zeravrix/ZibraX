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
