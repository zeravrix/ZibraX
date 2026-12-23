import test from 'node:test';
import assert from 'node:assert/strict';
import {
  pushNavHistory,
  popNavHistory,
  toChronologicalChapters,
  clampZoom,
  needsNextChapterFetch,
  getNextSequentialPageToLoad,
  alignDoubleSpreadIndex,
  computeDoubleNavStep,
  computeSinglePageSize,
  computeDoubleSpreadSizes,
  computeCoverGridColumns,
  formatFeedDateGroup,
  groupFeedItemsByDate,
  pickNewestChapter,
  groupHistoryByDate,
  computeMangaProgressRatio,
  computeVirtualWindow,
  findChapterJumpIndex,
} from './readerNav.js';

test('navigation history pops sequentially without ping-ponging', () => {
  let nav = { stack: [], currentScreen: 'history' };
  nav = pushNavHistory(nav.stack, nav.currentScreen, 'explore');
  nav = pushNavHistory(nav.stack, nav.currentScreen, 'details');
  nav = pushNavHistory(nav.stack, nav.currentScreen, 'reader');

  assert.equal(nav.currentScreen, 'reader');
  assert.deepEqual(nav.stack, ['history', 'explore', 'details']);

  // 1st Back -> details
  nav = popNavHistory(nav.stack, nav.currentScreen, true);
  assert.equal(nav.currentScreen, 'details');
  assert.deepEqual(nav.stack, ['history', 'explore']);

  // 2nd Back -> explore (NOT reader!)
  nav = popNavHistory(nav.stack, nav.currentScreen, true);
  assert.equal(nav.currentScreen, 'explore');
  assert.deepEqual(nav.stack, ['history']);

  // 3rd Back -> history
  nav = popNavHistory(nav.stack, nav.currentScreen, true);
  assert.equal(nav.currentScreen, 'history');
  assert.deepEqual(nav.stack, []);

  // 4th Back on empty stack -> stays on history
  nav = popNavHistory(nav.stack, nav.currentScreen, true);
  assert.equal(nav.currentScreen, 'history');
});

test('toChronologicalChapters normalizes descending and ascending lists', () => {
  const desc = [
    { id: 'c3', title: 'Chapter 3', number: 3 },
    { id: 'c2', title: 'Chapter 2', number: 2 },
    { id: 'c1', title: 'Chapter 1', number: 1 },
  ];
  assert.deepEqual(toChronologicalChapters(desc).map(c => c.id), ['c1', 'c2', 'c3']);

  const asc = [
    { id: 'c1', title: 'Chapter 1', number: 1 },
    { id: 'c2', title: 'Chapter 2', number: 2 },
    { id: 'c3', title: 'Chapter 3', number: 3 },
  ];
  assert.deepEqual(toChronologicalChapters(asc).map(c => c.id), ['c1', 'c2', 'c3']);

  const mixedTextDesc = [
    { id: 'notice', title: 'Hiatus Notice', number: null },
    { id: 'c2', title: 'Ch. 2 - Battle', number: null },
    { id: 'c1', title: 'Ch. 1 - Start', number: null },
    { id: 'pro', title: 'Prologue', number: null },
  ];
  assert.deepEqual(toChronologicalChapters(mixedTextDesc).map(c => c.id), ['pro', 'c1', 'c2', 'notice']);
});

test('sequential page loader loads strictly in forward order up to +3 pages across chapters', () => {
  const flatPages = [
    { key: 'ch1:0' },
    { key: 'ch1:1' },
    { key: 'ch1:2' },
    { key: 'ch2:0' },
    { key: 'ch2:1' },
    { key: 'ch2:2' },
  ];
  const states = {};

  // Starts strictly at index 0
  assert.equal(getNextSequentialPageToLoad(flatPages, states, 0, 3), 0);
  states['ch1:0'] = 'loading';
  // Waits while index 0 is loading
  assert.equal(getNextSequentialPageToLoad(flatPages, states, 0, 3), null);

  // Index 0 finishes -> moves strictly to 1, then 2, then 3 (ch2:0 across chapter boundary!)
  states['ch1:0'] = 'loaded';
  assert.equal(getNextSequentialPageToLoad(flatPages, states, 0, 3), 1);
  states['ch1:1'] = 'loaded';
  assert.equal(getNextSequentialPageToLoad(flatPages, states, 0, 3), 2);
  states['ch1:2'] = 'loaded';
  assert.equal(getNextSequentialPageToLoad(flatPages, states, 0, 3), 3);
  states['ch2:0'] = 'loaded';

  // Window [0..3] complete -> stops until user advances
  assert.equal(getNextSequentialPageToLoad(flatPages, states, 0, 3), null);

  // User moves to index 1 -> preloads index 4 (ch2:1)
  assert.equal(getNextSequentialPageToLoad(flatPages, states, 1, 3), 4);
  states['ch2:1'] = 'error'; // error must not stall queue
  assert.equal(getNextSequentialPageToLoad(flatPages, states, 2, 3), 5);
});

test('needsNextChapterFetch triggers within 3 pages of end', () => {
  assert.equal(needsNextChapterFetch(10, 5, 3, true), false);  // remaining = 4
  assert.equal(needsNextChapterFetch(10, 6, 3, true), false);  // remaining = 3 (pages 7,8,9 already loaded)
  assert.equal(needsNextChapterFetch(10, 7, 3, true), true);   // remaining = 2 < 3 -> fetch next chapter!
  assert.equal(needsNextChapterFetch(10, 9, 3, true), true);   // last page -> fetch next chapter!
  assert.equal(needsNextChapterFetch(10, 9, 3, false), false); // latest chapter -> no more
  assert.equal(needsNextChapterFetch(2, 0, 3, true), true);    // short 2-page chapter -> fetch immediately
});

test('clampZoom bounds properly', () => {
  assert.equal(clampZoom(20), 50);
  assert.equal(clampZoom(135), 135);
  assert.equal(clampZoom(400), 250);
});

test('double spread navigation aligns spreads and crosses chapter boundaries cleanly', () => {
  const mkChapter = (cid, len) =>
    Array.from({ length: len }, (_, pageIdx) => ({ key: `${cid}:${pageIdx}`, pageIdx, chapterTotalPages: len }));
  const flat = [...mkChapter('c1', 4), ...mkChapter('c2', 3)]; // [0..3], [4..6]

  // coverOffset = true: [0], [1,2], [3] | [4], [5,6]
  assert.equal(alignDoubleSpreadIndex(2, 2, true), 1);
  assert.equal(computeDoubleNavStep(flat, 0, 1, true), 1);
  assert.equal(computeDoubleNavStep(flat, 1, 1, true), 3);
  assert.equal(computeDoubleNavStep(flat, 3, 1, true), 4);
  assert.equal(computeDoubleNavStep(flat, 4, -1, true), 3);
  assert.equal(computeDoubleNavStep(flat, 2, -1, true), 0);

  // coverOffset = false: [0,1], [2,3] | [4,5], [6]
  assert.equal(alignDoubleSpreadIndex(1, 1, false), 0);
  assert.equal(computeDoubleNavStep(flat, 0, 1, false), 2);
  assert.equal(computeDoubleNavStep(flat, 2, 1, false), 4);
  assert.equal(computeDoubleNavStep(flat, 6, 1, false), 7);
  assert.equal(computeDoubleNavStep(flat, 4, -1, false), 2);
});

test('single and double page scalers fill available screen proportionally', () => {
  // Upscale small manga scan (600x900) to fill 1920x1080 screen height
  const up = computeSinglePageSize({ width: 600, height: 900 }, 1920, 1080, 100, 'screen');
  assert.deepEqual(up, { width: 720, height: 1080 });

  // Ultra-tall manhwa slice (720x3600) must stay readable width instead of 216px sliver
  const tall = computeSinglePageSize({ width: 720, height: 3600 }, 1400, 900, 100, 'screen');
  assert.equal(tall.width, 920);
  assert.equal(tall.height, 4600);

  // Double spread pairs scale both pages to equal height constrained by viewport width/height
  const pair = computeDoubleSpreadSizes(
    [{ key: 'p1' }, { key: 'p2' }],
    { p1: { width: 800, height: 1200 }, p2: { width: 800, height: 1200 } },
    1920,
    1080,
    100,
    2
  );
  assert.deepEqual(pair.p1, { width: 720, height: 1080 });
  assert.deepEqual(pair.p2, { width: 720, height: 1080 });

  // Narrow window clamps pair by width seamlessly
  const narrow = computeDoubleSpreadSizes(
    [{ key: 'p1' }, { key: 'p2' }],
    { p1: { width: 1000, height: 1200 }, p2: { width: 1000, height: 1200 } },
    1202,
    1080,
    100,
    2
  );
  assert.deepEqual(narrow.p1, { width: 600, height: 720 });
  assert.deepEqual(narrow.p2, { width: 600, height: 720 });
});

test('cover grid shrinks card width down to 60% before dropping columns', () => {
  // Desktop 1108px starts at 6 columns (~168px each)
  let cols = computeCoverGridColumns(1108, 0, { maxCardWidth: 190, minRatio: 0.6, gap: 20 });
  assert.equal(cols, 6);

  // Side resize narrower keeps 6 columns all the way down to 60% (114px * 6 + 100 = 784px)
  cols = computeCoverGridColumns(900, cols, { maxCardWidth: 190, minRatio: 0.6, gap: 20 });
  assert.equal(cols, 6);
  cols = computeCoverGridColumns(784, cols, { maxCardWidth: 190, minRatio: 0.6, gap: 20 });
  assert.equal(cols, 6);

  // Only once card width would drop below 60% (<114px) does it drop to 5 columns
  cols = computeCoverGridColumns(770, cols, { maxCardWidth: 190, minRatio: 0.6, gap: 20 });
  assert.equal(cols, 5);

  // Expanding adds a column cleanly once cards would exceed 190px
  cols = computeCoverGridColumns(1050, cols, { maxCardWidth: 190, minRatio: 0.6, gap: 20 });
  assert.equal(cols, 6);
});

test('feed groups items by Today, Yesterday, and dd.mm newest-first', () => {
  const now = new Date(2026, 11, 6, 15, 30, 0).getTime(); // Dec 6, 2026
  const todayTs = new Date(2026, 11, 6, 9, 0, 0).getTime();
  const yestTs = new Date(2026, 11, 5, 18, 0, 0).getTime();
  const dec01Ts = new Date(2026, 11, 1, 12, 0, 0).getTime();

  assert.equal(formatFeedDateGroup(todayTs, now), 'Today');
  assert.equal(formatFeedDateGroup(yestTs, now), 'Yesterday');
  assert.equal(formatFeedDateGroup(dec01Ts, now), '01.12');
  assert.equal(formatFeedDateGroup(null, now), 'Unknown');

  const sections = groupFeedItemsByDate(
    [
      { manga: { id: 'old' }, chapter: { upload_date: dec01Ts }, cachedAt: now },
      { manga: { id: 'none' }, chapter: { upload_date: null }, cachedAt: now },
      { manga: { id: 'today' }, chapter: { upload_date: todayTs }, cachedAt: now - 1000 },
      { manga: { id: 'yest' }, chapter: { upload_date: yestTs }, cachedAt: now },
    ],
    now
  );

  assert.deepEqual(
    sections.map((s) => [s.label, s.items.map((i) => i.manga.id)]),
    [
      ['Today', ['today']],
      ['Yesterday', ['yest']],
      ['01.12', ['old']],
      ['Unknown', ['none']],
    ]
  );
});

test('pickNewestChapter prefers latest upload_date, then highest number', () => {
  const dated = pickNewestChapter([
    { id: 'c10', title: 'Ch 10', number: 10, upload_date: 1000 },
    { id: 'c12', title: 'Ch 12', number: 12, upload_date: 3000 },
    { id: 'c99-bonus', title: 'Bonus 99', number: 99, upload_date: 2000 },
    { id: 'c-nodate', title: 'Ch 50', number: 50, upload_date: null },
  ]);
  assert.equal(dated.id, 'c12');

  const tiedDate = pickNewestChapter([
    { id: 'c11', title: 'Ch 11', number: 11, upload_date: 5000 },
    { id: 'c12', title: 'Ch 12', number: 12, upload_date: 5000 },
  ]);
  assert.equal(tiedDate.id, 'c12');

  const undated = pickNewestChapter([
    { id: 'c5', title: 'Ch 5', number: 5, upload_date: null },
    { id: 'c12', title: 'Ch 12', number: 12, upload_date: null },
    { id: 'c8', title: 'Ch 8', number: 8, upload_date: null },
  ]);
  assert.equal(undated.id, 'c12');
});

test('history groups by last_read_at and places opened-only items last', () => {
  const now = new Date(2026, 11, 6, 15, 30, 0).getTime();
  const todayTs = new Date(2026, 11, 6, 10, 0, 0).getTime();
  const yestTs = new Date(2026, 11, 5, 19, 0, 0).getTime();
  const olderTs = new Date(2026, 11, 2, 11, 0, 0).getTime();

  const sections = groupHistoryByDate(
    [
      { id: 'opened', last_read_at: null, last_accessed: now },
      { id: 'older', last_read_at: olderTs, last_accessed: olderTs },
      { id: 'today', last_read_at: todayTs, last_accessed: todayTs },
      { id: 'yest', last_read_at: yestTs, last_accessed: now - 100 },
    ],
    now
  );

  assert.deepEqual(
    sections.map((s) => [s.label, s.items.map((i) => i.id)]),
    [
      ['Today', ['today']],
      ['Yesterday', ['yest']],
      ['02.12', ['older']],
      ['Opened', ['opened']],
    ]
  );
});

test('manga progress drops from 100% when new unread chapters appear', () => {
  // 100/100 completed => 1.0 (100%)
  assert.equal(
    computeMangaProgressRatio({
      cached_chapter_count: 100,
      read_chapters: 100,
      page_index: 19,
      total_pages: 20,
    }),
    1
  );

  // Chapter 101 arrives => 100/101 => capped at 0.99 (99%, never falsely 100%)
  const updated = computeMangaProgressRatio({
    cached_chapter_count: 101,
    read_chapters: 100,
    page_index: 19,
    total_pages: 20,
  });
  assert.equal(Math.round(updated * 100), 99);
});

test('virtual window and jump finder handle 5,000+ chapters cleanly', () => {
  const chapters = Array.from({ length: 5500 }, (_, i) => ({
    id: `ch-${5500 - i}`,
    title: `Chapter ${5500 - i}`,
    number: 5500 - i,
  }));

  const win = computeVirtualWindow(chapters.length, 56 * 2400, 720, 56, 8);
  assert.equal(win.totalHeight, 5500 * 56);
  assert.ok(win.startIndex <= 2400 && win.endIndex > 2410);
  assert.ok(win.endIndex - win.startIndex < 40);

  assert.equal(findChapterJumpIndex(chapters, '3421'), 5500 - 3421);
  assert.equal(findChapterJumpIndex(chapters, 'Chapter 12'), 5500 - 12);
});
