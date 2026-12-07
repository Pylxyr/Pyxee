<script lang="ts">
  import type { ArtistRefDto } from '$lib/bindings/ArtistRefDto';
  import { reveal } from '$lib/motion';
  import IconButton from './IconButton.svelte';
  import Thumb from './Thumb.svelte';

  /**
   * A chart of artists, in rank order: a row opens the artist's page, and the button beside it plays their mix (only
   * for an artist the chart offers a station for).
   */
  let { artists, label, onopen, onmix }: {
    artists: ArtistRefDto[];
    label: string;
    onopen: (artist: ArtistRefDto) => void;
    onmix: (artist: ArtistRefDto & { station: string }) => void;
  } = $props();
</script>

<ol class="tracklist rank-list" aria-label={label}>
  {#each artists as a, i (a.id)}
    <li class="trow" use:reveal>
      <button class="trow-main" onclick={() => onopen(a)}>
        <span class="trow-idx rank" aria-hidden="true">{i + 1}</span>
        <Thumb src={a.thumbnail} seed={a.id} size={40} rounded="r-full" />
        <span class="trow-text">
          <span class="trow-title" dir="auto"><span class="sr-only">Number {i + 1}:</span> {a.name}</span>
          {#if a.subtitle}<span class="trow-artist" dir="auto">{a.subtitle}</span>{/if}
        </span>
        <span></span>
      </button>
      {#if a.station}
        {@const station = a.station}
        <span class="rank-mix">
          <IconButton icon="radio" label="Play {a.name} mix" onclick={() => onmix({ ...a, station })} />
        </span>
      {/if}
    </li>
  {/each}
</ol>

<style>
  .rank-list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .rank {
    color: var(--fg);
    font-weight: 600;
    font-size: 14px;
  }
  .rank-mix {
    flex: none;
    padding-right: 8px;
  }
</style>
