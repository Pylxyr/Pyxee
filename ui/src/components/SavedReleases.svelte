<script lang="ts">
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { forgetRelease, isAlbumRelease } from '$lib/actions';
  import { reveal } from '$lib/motion';
  import Icon from './Icon.svelte';
  import SectionHead from './SectionHead.svelte';
  import Thumb from './Thumb.svelte';

  /**
   * The albums (Albums tab) or playlists (Playlists tab) of YouTube Music saved to the library, as covers that open their
   * page. Each has a button on its corner that takes it out of the library again (with Undo). Nothing when none is saved.
   */
  let { kind }: { kind: 'albums' | 'playlists' } = $props();
  const shown = $derived(library.savedReleases.filter((r) => isAlbumRelease(r.id) === (kind === 'albums')));
  const heading = $derived(kind === 'albums' ? 'Saved albums' : 'Saved from YouTube Music');
</script>

{#if shown.length > 0}
  <SectionHead count={shown.length}>{heading}</SectionHead>
  <ul class="cover-grid" aria-label={heading}>
    {#each shown as r (r.id)}
      <li class="saved-tile" use:reveal>
        <button class="cover-tile" onclick={() => nav.openRelease({ id: r.id, title: r.title, subtitle: r.subtitle, thumbnail: r.thumbnail, artist: r.artist })}>
          <span class="cover-art block"><Thumb src={r.thumbnail} seed={r.id} size={160} fill rounded="r-sm" /></span>
          <span class="trow-title mt-2 block" dir="auto">{r.title}</span>
          <span class="trow-artist block" dir="auto">{r.artist || r.subtitle}</span>
        </button>
        <button class="saved-forget" aria-label="Remove {r.title} from your library" title="Remove from your library" onclick={() => void forgetRelease(r.id, r.title)}><Icon name="close" size={16} /></button>
      </li>
    {/each}
  </ul>
{/if}

<style>
  /* The Remove button sits on the cover's corner, as a playlist tile's More: shown on hover or focus, always on touch. */
  .saved-tile {
    position: relative;
  }
  .saved-forget {
    position: absolute;
    top: 6px;
    right: 6px;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    background: color-mix(in oklab, var(--solid-2) 88%, transparent);
    color: var(--fg);
    box-shadow: 0 2px 8px -2px rgb(0 0 0 / 0.35);
    opacity: 0;
    transition: opacity var(--dur-fast) var(--ease-out);
  }
  .saved-tile:hover .saved-forget,
  .saved-forget:focus-visible {
    opacity: 1;
  }
  @media (pointer: coarse) {
    .saved-forget {
      opacity: 1;
    }
  }
</style>
