<script lang="ts">
  import type { GenreDto } from '$lib/bindings/GenreDto';
  import { GENRES_SHOWN } from '$lib/genres';
  import { hscroll, keepInRow } from '$lib/scrollrow';
  import { prefersReducedMotion } from '$lib/motion';
  import { linearEasing, simulateSpring, supportsLinearEasing, type SpringSpec } from '$lib/spring';

  /**
   * YouTube Music's genres as a row of chips, with "For you" (the usual page) first and "Charts" next when `oncharts` is
   * given. Only the first few genres show; the rest are behind "More genres", unless the one picked is among them.
   */
  let { genres, selected, charts = false, onselect, oncharts }: {
    genres: GenreDto[];
    selected: GenreDto | null;
    /** The charts are shown (then neither "For you" nor a genre is). */
    charts?: boolean;
    onselect: (genre: GenreDto | null) => void;
    oncharts?: () => void;
  } = $props();

  let expanded = $state(false);
  const hiddenPicked = $derived(selected !== null && genres.findIndex((g) => g.params === selected.params) >= GENRES_SHOWN);
  const shown = $derived(expanded || hiddenPicked ? genres : genres.slice(0, GENRES_SHOWN));

  // The row scrolls sideways in a narrow window: bring the chosen genre into view.
  let row = $state<HTMLElement>();
  $effect(() => {
    void selected;
    void charts;
    if (row) keepInRow(row, row.querySelector<HTMLElement>('[aria-pressed="true"]'), 56);
  });

  /*
   * The pressed look is one "needle" behind the row that springs from the old choice to the new one (a slight overshoot,
   * then still), so the eye follows the change instead of seeing one pill go dark and another light. It is placed without
   * motion when the row first shows, when it re-wraps (a resize) and when reduced motion is asked for. One-shot: nothing
   * runs while the row is still.
   */
  const NEEDLE_SPRING: SpringSpec = { stiffness: 420, damping: 30 };
  let needle = $state<HTMLElement>();
  let placed = $state(false);
  let at: { x: number; y: number; w: number; h: number } | null = null;
  const frame = (r: { x: number; y: number; w: number; h: number }) => ({ transform: `translate(${r.x}px, ${r.y}px)`, width: `${r.w}px`, height: `${r.h}px` });
  function place(animate: boolean) {
    const on = row?.querySelector<HTMLElement>('[aria-pressed="true"]');
    if (!needle || !on) {
      placed = false;
      at = null;
      return;
    }
    const to = { x: on.offsetLeft, y: on.offsetTop, w: on.offsetWidth, h: on.offsetHeight };
    const from = at;
    at = to;
    Object.assign(needle.style, frame(to));
    placed = true;
    if (!animate || !from || (from.x === to.x && from.y === to.y && from.w === to.w) || prefersReducedMotion()) return;
    if (typeof needle.animate !== 'function' || !supportsLinearEasing()) return;
    const run = simulateSpring(NEEDLE_SPRING, 0);
    needle.animate([frame(from), frame(to)], { duration: run.duration, easing: linearEasing(run) });
  }
  $effect(() => {
    void selected;
    void charts;
    void shown.length;
    place(true);
  });
  $effect(() => {
    if (!row || typeof ResizeObserver !== 'function') return;
    const watch = new ResizeObserver(() => place(false));
    watch.observe(row);
    return () => watch.disconnect();
  });
</script>

<div class="chips" role="group" aria-label="Genres" bind:this={row} use:hscroll data-needle={placed ? '' : undefined}>
  <span class="chip-needle" aria-hidden="true" bind:this={needle}></span>
  <button class="chip" aria-pressed={selected === null && !charts} onclick={() => onselect(null)}>For you</button>
  {#if oncharts}
    <button class="chip" aria-pressed={charts} onclick={() => oncharts()}>Charts</button>
  {/if}
  {#each shown as g (g.params)}
    <button class="chip" aria-pressed={selected?.params === g.params} onclick={() => onselect(g)}>{g.title}</button>
  {/each}
  {#if genres.length > GENRES_SHOWN && !(expanded || hiddenPicked)}
    <button class="chip chip-more" onclick={() => (expanded = true)}>More genres</button>
  {/if}
</div>
