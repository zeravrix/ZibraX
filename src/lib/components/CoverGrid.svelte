<script>
  import { onDestroy } from 'svelte';
  import CoverCard from './CoverCard.svelte';
  import EmptyState from './EmptyState.svelte';
  import { openManga, navigate } from '../stores/app.svelte.js';
  import { computeCoverGridColumns } from '../utils/readerNav.js';

  export let mangas = [];
  export let progressMap = {};
  export let favoritesSet = new Set();
  export let onToggleFavorite = null;
  export let onDelete = null;
  export let onSetStatus = null;
  export let emptyMessage = "No titles found";
  export let emptyActionLabel = "Explore Manga";
  export let onEmptyAction = () => navigate('explore');

  let gridEl = null;
  let gridCols = 0;
  let gridObserver = null;

  function updateGridCols(el) {
    if (!el) return;
    const style = typeof getComputedStyle === 'function' ? getComputedStyle(el) : null;
    const gap = parseFloat(style?.columnGap || style?.gap) || 20;
    const width = el.clientWidth;
    if (width > 0) {
      gridCols = computeCoverGridColumns(width, gridCols, {
        maxCardWidth: 190,
        minRatio: 0.6,
        gap,
      });
    }
  }

  $: if (gridEl) {
    gridObserver?.disconnect();
    updateGridCols(gridEl);
    if (typeof ResizeObserver !== 'undefined') {
      gridObserver = new ResizeObserver(() => updateGridCols(gridEl));
      gridObserver.observe(gridEl);
    }
  } else {
    gridObserver?.disconnect();
    gridObserver = null;
  }

  onDestroy(() => {
    gridObserver?.disconnect();
    gridObserver = null;
  });
</script>

{#if mangas.length === 0}
  <EmptyState
    title="Nothing here yet..."
    description={emptyMessage}
    actionLabel={emptyActionLabel}
    onAction={onEmptyAction}
  />
{:else}
  <div
    class="cover-grid"
    bind:this={gridEl}
    style={gridCols > 0 ? `grid-template-columns: repeat(${gridCols}, minmax(0, 1fr));` : undefined}
  >
    {#each mangas as manga, idx (manga.id)}
      <CoverCard
        {manga}
        priority={idx < 12}
        progress={progressMap[manga.id] || 0}
        isFavorite={favoritesSet.has(manga.id)}
        onToggleFavorite={onToggleFavorite ? () => onToggleFavorite(manga) : null}
        onDelete={onDelete ? () => onDelete(manga) : null}
        onSetStatus={onSetStatus ? (status) => onSetStatus(manga, status) : null}
        on:click={() => openManga(manga)}
      />
    {/each}
  </div>
{/if}

<style>
  .cover-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(114px, 1fr));
    gap: var(--z-space-5);
    padding: var(--z-space-4) 0;
    width: 100%;
  }

  .cover-grid > :global(*) {
    content-visibility: auto;
    contain-intrinsic-size: 165px 275px;
  }

  @media (min-width: 1400px) {
    .cover-grid {
      gap: var(--z-space-6);
    }
  }
</style>
