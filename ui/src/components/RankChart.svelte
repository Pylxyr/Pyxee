<script lang="ts">
  import type { TrackDto } from '$lib/bindings/TrackDto';
  import { artistOf, formatTime, titleOf } from '$lib/format';
  import { openTrackMenu } from '$lib/menu';
  import Thumb from './Thumb.svelte';

  /**
   * A real ranking, so it is numbered: big ranks, the first three in the accent, two columns read down then across when
   * its box is wide enough (Home's "On repeat", an artist's top songs). A right-click opens the song's menu.
   */
  let { tracks, label, onplay }: { tracks: TrackDto[]; label: string; onplay: (index: number) => void } = $props();
</script>

<div class="chart-box">
  <ol class="chart" aria-label={label} style="--rows:{Math.ceil(tracks.length / 2)}">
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
