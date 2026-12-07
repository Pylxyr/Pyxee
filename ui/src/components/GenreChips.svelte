<script lang="ts">
  import type { GenreDto } from '$lib/bindings/GenreDto';
  import { GENRES_SHOWN } from '$lib/genres';
  import { hscroll, keepInRow } from '$lib/scrollrow';
  import { needle } from '$lib/needle';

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

</script>

<div class="chips" role="group" aria-label="Genres" bind:this={row} use:hscroll use:needle={{ key: `${selected?.params ?? ''}|${charts}|${shown.length}` }}>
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
