<script lang="ts">
  import { library } from '$lib/library.svelte';
  import { local } from '$lib/local.svelte';
  import { nav } from '$lib/nav.svelte';
  import { prefs, type AlbumSort } from '$lib/prefs.svelte';
  import { Loaded } from '$lib/loaded.svelte';
  import { reveal } from '$lib/motion';
  import { shownAlbums, type AlbumFilter } from '$lib/albums';
  import type { AlbumsDto } from '$lib/bindings/AlbumsDto';
  import Button from './Button.svelte';
  import EmptyState from './EmptyState.svelte';
  import Segmented from './Segmented.svelte';
  import Select from './Select.svelte';
  import Skeleton from './Skeleton.svelte';
  import Thumb from './Thumb.svelte';

  /** Library's Albums: the albums of the saved songs and of the songs on this device, as covers. */
  let { onrefresh, refreshing }: { onrefresh: () => void; refreshing: boolean } = $props();

  const source = new Loaded<AlbumsDto>();
  // Read again whenever the library or the device's songs change (a like, a playlist, a scan, Refresh covers).
  $effect(() => {
    void library.revision;
    void local.info.revision;
    const b = library.backend;
    if (!b) return;
    void source.load(() => b.libraryAlbums());
  });

  let query = $state('');
  let filter = $state<AlbumFilter>('all');
  const albums = $derived(source.data?.albums ?? []);
  const withoutAlbum = $derived(source.data?.withoutAlbum ?? 0);
  // The filter only shows when there is something to tell apart.
  const both = $derived(albums.some((a) => a.source === 'saved') && albums.some((a) => a.source === 'device'));
  const shown = $derived(shownAlbums(albums, prefs.albumSort, both ? filter : 'all', query));
  const hasYears = $derived(albums.some((a) => a.year !== null));

  const sorts = $derived([
    { value: 'added', label: 'Recently added' },
    { value: 'title', label: 'Title' },
    { value: 'artist', label: 'Artist' },
    ...(hasYears || prefs.albumSort === 'year' ? [{ value: 'year', label: 'Year' }] : []),
  ]);
  const filters: { id: AlbumFilter; label: string }[] = [
    { id: 'all', label: 'All' },
    { id: 'saved', label: 'Saved' },
    { id: 'device', label: 'On this device' },
  ];

  const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
  const subtitle = (a: (typeof albums)[number]) => [a.artist, a.year].filter(Boolean).join(' · ');
</script>

{#if source.error}<p class="accent-text mb-3" role="alert">{source.error}</p>{/if}
{#if !source.loaded && !source.error}
  <Skeleton rows={8} />
{:else if albums.length === 0}
  <EmptyState icon="library" title="No albums yet" text="The albums of the songs you like or put in playlists show up here, and those of the music on this device." />
  {#if withoutAlbum > 0}
    <div class="toolbar justify-center">
      <Button onclick={onrefresh} disabled={refreshing} aria-busy={refreshing}>{refreshing ? 'Looking up albums…' : `Find the albums of ${count(withoutAlbum, 'saved song', 'saved songs')}`}</Button>
    </div>
  {/if}
{:else}
  <div class="toolbar">
    <input class="field albums-search" type="search" aria-label="Search your albums" placeholder="Search your albums" autocomplete="off" bind:value={query} />
    {#if both}<Segmented items={filters} value={filter} onselect={(id) => (filter = id)} label="Show albums" mode="toggle" />{/if}
    <Select class="albums-sort" label="Sort albums" value={prefs.albumSort} options={sorts} onchange={(v) => prefs.setAlbumSort(v as AlbumSort)} />
  </div>
  <div class="albums-count mt-2">
    <p class="muted nums" role="status">
      {count(shown.length, 'album', 'albums')}{#if withoutAlbum > 0}<span>{` · ${count(withoutAlbum, 'saved song does', 'saved songs do')} not name ${withoutAlbum === 1 ? 'its' : 'their'} album yet.`}</span>{/if}
    </p>
    {#if withoutAlbum > 0}
      <Button size="sm" onclick={onrefresh} disabled={refreshing} aria-busy={refreshing} title="Look up the album of every saved song (Refresh covers)">{refreshing ? 'Looking them up…' : 'Look them up'}</Button>
    {/if}
  </div>
  {#if shown.length === 0}
    <EmptyState icon="search" title="No albums match" text="Try another word, or show all albums." />
  {:else}
    <ul class="cover-grid mt-4" aria-label="Albums">
      {#each shown as a (a.key)}
        <li use:reveal>
          <button class="cover-tile" onclick={() => nav.openAlbum(a.key)}>
            <span class="cover-art block"><Thumb src={a.thumbnail} seed={a.key} size={160} fill rounded="r-sm" /></span>
            <span class="trow-title mt-2 block" dir="auto">{a.title}</span>
            <span class="trow-artist block" dir="auto">{subtitle(a)}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
{/if}

<style>
  .albums-search {
    flex: 1 1 140px;
    min-width: 0;
    max-width: 320px;
  }
  .toolbar :global(.albums-sort) {
    flex: none;
    width: auto;
    min-width: 156px;
    margin-left: auto;
  }
  .albums-count {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
  }
</style>
