<script lang="ts">
  /**
   * A few lines about the artist of the song that plays, with the way to their page: the About tab of the side panel and
   * of Now Playing. Asked for only while it shows (see about.svelte.ts).
   */
  import { about, aboutName } from '$lib/about.svelte';
  import { goToArtist } from '$lib/actions';
  import { artistOf } from '$lib/format';
  import { isLocalKey } from '$lib/keys';
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { thisDevice } from '$lib/platform.svelte';
  import type { TrackDto } from '$lib/bindings/TrackDto';

  let { track, large = false, onopen }: {
    track: TrackDto;
    /** Now Playing's roomier type. */
    large?: boolean;
    /** Called before the artist's page opens (the side panel closes its drawer). */
    onopen?: () => void;
  } = $props();

  $effect(() => about.want(library.backend, track));

  const known = $derived(about.of(aboutName(track)));

  function open() {
    onopen?.();
    if (known?.id) nav.openArtist(known.name, known.id);
    else void goToArtist(track.artist);
  }
</script>

<div class="artist-about" class:large data-testid="artist-about">
  <p class="lane-about-name" dir="auto">{artistOf(track)}</p>
  {#if isLocalKey(track.key)}
    <p class="lane-about-text artist-about-text">A song from {thisDevice()}: there is nothing to look up about it.</p>
  {:else if known?.about}
    <p class="lane-about-text artist-about-text" dir="auto">{known.about}</p>
    <button class="btn-link" onclick={open}>Go to {known.name}</button>
  {:else if known}
    <p class="lane-about-text artist-about-text">YouTube Music has nothing written about this artist.</p>
    <button class="btn-link" onclick={open}>Go to the artist</button>
  {:else}
    <p class="lane-about-text artist-about-text muted" role="status">Looking up the artist…</p>
  {/if}
</div>

<style>
  .artist-about-text {
    display: block;
    margin: 0 0 10px;
    overflow: visible;
    font-size: 13.5px;
    line-height: 21px;
    white-space: pre-line;
  }
  .artist-about .btn-link {
    color: var(--accent-ink);
    font-size: 13px;
  }
  .large :global(.lane-about-name) {
    margin-bottom: 12px;
    font-size: 28px;
  }
  .large .artist-about-text {
    max-width: 62ch;
    font-size: 15.5px;
    line-height: 25px;
  }
  .large .btn-link {
    font-size: 14px;
  }
</style>
