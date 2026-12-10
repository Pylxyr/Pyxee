<script lang="ts">
  import type { TrackDto } from '$lib/bindings/TrackDto';
  import { artistOf, formatTime, titleOf } from '$lib/format';
  import { openTrackMenu } from '$lib/menu';
  import Thumb from './Thumb.svelte';
  import { measure } from '$lib/measure';

  /**
   * A real ranking, so it is numbered: big ranks, the first three in the accent, two columns read down then across when
   * its box is wide enough (Home's "On repeat", an artist's top songs). A right-click opens the song's menu.
   */
  let { tracks, label, onplay, fit = null }: {
    tracks: TrackDto[];
    label: string;
    onplay: (index: number) => void;
    /**
     * The height (px) the chart should fill exactly, as beside an artist's picture: its rows share it, and their covers
     * and ranks grow or shrink with them. Ignored when the rows would get too small to read; null: rows of their own size.
     */
    fit?: number | null;
  } = $props();

  /** Below this a row cannot hold a title and an artist: the chart keeps its own size instead. */
  const MIN_ROW = 44;
  const GAP = 2;
  /** Two columns from this width on: the `.chart` container query in home.css. */
  const TWO_COLUMNS = 820;

  let width = $state(0);
  const rows = $derived(width >= TWO_COLUMNS ? Math.ceil(tracks.length / 2) : tracks.length);
  const rowH = $derived(fit !== null && rows > 0 ? Math.floor((fit - GAP * (rows - 1)) / rows) : 0);
  const fitted = $derived(rowH >= MIN_ROW);
  // The cover follows the row (with room above and below), between a small and a generous size; the rank with it.
  const art = $derived(Math.max(32, Math.min(72, rowH - 12)));
  const rank = $derived(Math.max(22, Math.min(40, Math.round(art * 0.62))));
</script>

<div class="chart-box" use:measure={(w) => (width = w)}>
  <ol
    class="chart"
    aria-label={label}
    data-fit={fitted ? '' : undefined}
    style="--rows:{Math.ceil(tracks.length / 2)}{fitted ? `;--row-h:${rowH}px;--art:${art}px;--rank:${rank}px` : ''}"
  >
    {#each tracks as t, i (t.key)}
      <li oncontextmenu={(e) => openTrackMenu(t, { event: e, opener: e.currentTarget.querySelector<HTMLElement>('button') })}>
        <button class="chart-row" aria-label="Play {titleOf(t)}" onclick={() => onplay(i)}>
          <span class="chart-rank nums" aria-hidden="true">{String(i + 1).padStart(2, '0')}</span>
          <span class="chart-art"><Thumb src={t.thumbnail} seed={t.key} size={48} fill rounded="r-sm" /></span>
          <span class="chart-text"><span class="chart-title truncate" dir="auto">{titleOf(t)}</span><span class="chart-artist truncate" dir="auto">{artistOf(t)}</span></span>
          <span class="chart-time nums">{formatTime(t.durationMs)}</span>
        </button>
      </li>
    {/each}
  </ol>
</div>
