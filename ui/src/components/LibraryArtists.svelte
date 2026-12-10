<script lang="ts">
  import { count, songs } from '$lib/format';
  import { library } from '$lib/library.svelte';
  import { local } from '$lib/local.svelte';
  import { nav } from '$lib/nav.svelte';
  import { prefs, type ArtistSort } from '$lib/prefs.svelte';
  import { Loaded } from '$lib/loaded.svelte';
  import { reveal } from '$lib/motion';
  import { shownArtists } from '$lib/albums';
  import type { ArtistsDto } from '$lib/bindings/ArtistsDto';
  import EmptyState from './EmptyState.svelte';
  import Select from './Select.svelte';
  import Skeleton from './Skeleton.svelte';
  import Thumb from './Thumb.svelte';

  /**
   * Library's Artists: the artists of the saved songs and of the songs on this device, as portraits that open the
   * artist's page. A song by two artists counts for each.
   */
  const source = new Loaded<ArtistsDto>();
  // Read again whenever the library or the device's songs change (a like, a playlist, a scan).
  $effect(() => {
    void library.revision;
    void local.info.revision;
    const b = library.backend;
    if (!b) return;
    void source.load(() => b.libraryArtists());
  });

  let query = $state('');
  const artists = $derived(source.data?.artists ?? []);
  const shown = $derived(shownArtists(artists, prefs.artistSort, query));
  const sorts = [
    { value: 'songs', label: 'Most songs' },
    { value: 'name', label: 'Name' },
    { value: 'added', label: 'Recently added' },
  ];
</script>

{#if source.error}<p class="accent-text mb-3" role="alert">{source.error}</p>{/if}
{#if !source.loaded && !source.error}
  <Skeleton rows={8} />
{:else if artists.length === 0}
  <EmptyState icon="user" title="No artists yet" text="The artists of the songs you like or put in playlists show up here, and those of the music on this device." />
{:else}
  <div class="toolbar">
    <input class="field artists-search" type="search" aria-label="Search your artists" placeholder="Search your artists" autocomplete="off" bind:value={query} />
    <Select class="artists-sort" label="Sort artists" value={prefs.artistSort} options={sorts} onchange={(v) => prefs.setArtistSort(v as ArtistSort)} />
  </div>
  <p class="muted nums mt-2" role="status">{count(shown.length, 'artist', 'artists')}</p>
  {#if shown.length === 0}
    <EmptyState icon="search" title="No artists match" text="Try another word." />
  {:else}
    <ul class="portraits mt-4" aria-label="Artists">
      {#each shown as a (a.key)}
        <li use:reveal>
          <button class="portrait" aria-label="Open {a.name}, {songs(a.songCount)}" onclick={() => nav.openArtist(a.name)}>
            <span class="portrait-face"><Thumb src={a.thumbnail} seed={a.key} size={160} fill rounded="r-full" /></span>
            <span class="trow-title block" dir="auto">{a.name}</span>
            <span class="trow-artist block nums">{songs(a.songCount)}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
{/if}

<style>
  .artists-search {
    flex: 1 1 140px;
    min-width: 0;
    max-width: 320px;
  }
  .toolbar :global(.artists-sort) {
    flex: none;
    width: auto;
    min-width: 156px;
    margin-left: auto;
  }
</style>
