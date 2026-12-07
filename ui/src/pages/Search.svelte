<script lang="ts">
  import { player } from '$lib/player.svelte';
  import { search } from '$lib/search.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { messageOf } from '$lib/backend';
  import { reveal } from '$lib/motion';
  import type { SearchFilterDto } from '$lib/bindings/SearchFilterDto';
  import Button from '../components/Button.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import ScrollPage from '../components/ScrollPage.svelte';
  import Segmented from '../components/Segmented.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import Thumb from '../components/Thumb.svelte';
  import { artistOf, titleOf } from '$lib/format';
  import TrackList from '../components/TrackList.svelte';
  import TrackRow from '../components/TrackRow.svelte';
  import { withKeys } from '$lib/keys';

  const labels: Record<SearchFilterDto, string> = {
    all: 'All', songs: 'Songs', videos: 'Videos', albums: 'Albums', artists: 'Artists', playlists: 'Playlists',
  };
  const hint = $derived(
    search.error?.kind === 'offline'
      ? 'Check your internet connection, then try again.'
      : search.error?.kind === 'toolMissing'
        ? 'This search needs yt-dlp, which Pyxee does not include. Open Settings, then Updates, and install yt-dlp.'
        : search.error?.kind === 'rateLimited'
          ? 'Wait a little while before searching again.'
          : '',
  );
  // The one short sentence a screen reader hears (the list itself is not a live region: it would read every row).
  const status = $derived(
    search.status === 'loading'
      ? 'Searching'
      : search.status === 'error'
        ? 'The search failed'
        : search.status === 'ready'
          ? search.items.length === 0
            ? 'Nothing found'
            : `${search.items.length} ${search.items.length === 1 ? 'result' : 'results'}`
          : '',
  );
  // Results of the same query stay up, dimmed, while another filter loads.
  const showList = $derived(search.status === 'ready' || (search.status === 'loading' && search.reloading));
  const rows = $derived(withKeys(search.items, (i) => (i.type === 'track' ? i.track.key : `${i.type}:${i.key}`)));
  /** The songs of a playlist link, in the order YouTube lists them. */
  const listTracks = $derived(search.items.flatMap((i) => (i.type === 'track' ? [i.track] : [])));

  /** The best match, for the card above the list: the first song of a plain search (not a link to a whole playlist). */
  const top = $derived.by(() => {
    if (search.listLink || (search.filter !== 'all' && search.filter !== 'songs')) return null;
    const first = search.items[0];
    return first && first.type === 'track' && search.items.length > 1 ? first.track : null;
  });

  /** The Play all and Shuffle buttons of a pasted playlist. A row plays from its song and leaves shuffle alone. */
  function playList(shuffle: boolean) {
    if (listTracks.length === 0) return;
    if (shuffle !== player.state.shuffle) player.toggleShuffle();
    player.playTracks(listTracks);
  }

  function saveList() {
    const tracks = listTracks;
    nav.namePrompt = {
      title: 'Save as playlist',
      initial: '',
      confirm: 'Save',
      run: async (name) => {
        const id = await library.backend!.playlistCreate(name, tracks).catch((e) => Promise.reject(messageOf(e)));
        snackbar.push(`Saved ${tracks.length} ${tracks.length === 1 ? 'song' : 'songs'} as ${name.trim()}`, { action: { label: 'Open', run: () => nav.openPlaylist(id) } });
      },
    };
  }

  /** An album or playlist result opens a page of its songs (`key` is `yt-album:<id>` or `yt-playlist:<id>`). */
  function openList(key: string, title: string, artist: string, subtitle: string, thumbnail: string | null) {
    const id = key.slice(key.indexOf(':') + 1);
    if (id) nav.openRelease({ id, title, artist, subtitle, thumbnail });
  }

  const filters = $derived(
    search.filters.map((f) => ({
      id: f.filter,
      label: labels[f.filter],
      disabled: !f.supported,
      title: f.supported ? undefined : 'Not available with the current music source yet',
    })),
  );
</script>

<ScrollPage>
  {#snippet header()}
    {#if search.query || search.status !== 'idle'}
      <PageHeader title="Results for “{search.query}”" inline>
        <Segmented mode="toggle" items={filters} value={search.filter} onselect={(f) => search.setFilter(f)} label="Filter results" />
      </PageHeader>
    {/if}
  {/snippet}

  {#if !search.query && search.status === 'idle'}
    <EmptyState icon="search" title="Search" text="Find songs, videos, albums, artists and playlists. Type above and press Enter." />
  {:else}
    <p class="sr-only" role="status">{status}</p>
    <div aria-busy={search.status === 'loading'}>
      {#if search.status === 'loading' && !search.reloading}
        <Skeleton rows={8} />
      {:else if search.status === 'error' && search.error}
        <div class="notice" role="alert">
          <p class="t-strong">{search.error.message}</p>
          {#if hint}<p class="muted mt-1">{hint}</p>{/if}
          {#if search.error.kind !== 'unsupported'}
            <Button class="mt-3" variant="primary" onclick={() => search.retry()}>Try again</Button>
          {/if}
        </div>
      {:else if search.status === 'ready' && search.items.length === 0}
        <EmptyState icon="search" title="No results" text="Nothing matched “{search.query}”. Try different words or another filter." />
      {:else if showList}
        <!-- route-in: a new set of results (after the skeleton) arrives with the container. Each row (and its cover) reveals itself as it scrolls into view. A filter change keeps this element, so its dimming stays smooth. -->
        <div class="results route-in" data-dim={search.status === 'loading'}>
        {#if search.listLink}
          <div class="toolbar">
            <Button variant="primary" onclick={() => playList(false)}>Play all</Button>
            <Button onclick={() => playList(true)}>Shuffle</Button>
            <Button onclick={saveList}>Save as playlist</Button>
            <span class="muted ml-auto">{listTracks.length} {listTracks.length === 1 ? 'song' : 'songs'}</span>
          </div>
        {/if}
        {#if top}
          <section class="top-result" aria-label="Top result">
            <h2 class="t-lead">Top result</h2>
            <div class="top-card">
              <Thumb src={top.thumbnail} seed={top.key} size={112} rounded="r-md" />
              <div class="min-w-0">
                <p class="top-title truncate" dir="auto">{titleOf(top)}</p>
                <p class="muted truncate" dir="auto">Song · {artistOf(top)}</p>
                <Button class="mt-3" variant="primary" onclick={() => player.playTracks([top])}>Play</Button>
              </div>
            </div>
          </section>
          <h2 class="t-lead top-more">Songs</h2>
        {/if}
        <TrackList label="Results" head={false}>
          {#each rows as r (r.key)}
            {@const item = r.item}
            {@const i = r.index}
            {#if item.type === 'track'}
              {@const t = item.track}
              <TrackRow track={t} index={i} onplay={() => (search.listLink ? player.playTracks(listTracks, i) : player.playTracks([t]))} />
            {:else if item.type === 'artist'}
              <li class="trow" use:reveal>
                <button class="trow-main" onclick={() => search.run(item.name, 'songs')}>
                  <span class="trow-idx" aria-hidden="true"></span>
                  <Thumb src={item.thumbnail} seed={item.key} size={40} rounded="r-full" />
                  <span class="trow-text">
                    <span class="trow-title">{item.name}</span>
                    <span class="trow-artist">Artist · show songs</span>
                  </span>
                  <span></span>
                </button>
              </li>
            {:else if item.type === 'album'}
              <li class="trow" use:reveal>
                <button class="trow-main" onclick={() => openList(item.key, item.title, item.artist, item.subtitle, item.thumbnail)}>
                  <span class="trow-idx" aria-hidden="true"></span>
                  <Thumb src={item.thumbnail} seed={item.key} size={40} rounded="r-sm" />
                  <span class="trow-text">
                    <span class="trow-title" dir="auto">{item.title}</span>
                    <span class="trow-artist" dir="auto">{[item.subtitle, item.artist].filter(Boolean).join(' · ')}</span>
                  </span>
                  <span></span>
                </button>
              </li>
            {:else}
              <li class="trow" use:reveal>
                <button class="trow-main" onclick={() => openList(item.key, item.title, item.uploader, 'Playlist', item.thumbnail)}>
                  <span class="trow-idx" aria-hidden="true"></span>
                  <Thumb src={item.thumbnail} seed={item.key} size={40} rounded="r-sm" />
                  <span class="trow-text">
                    <span class="trow-title" dir="auto">{item.title}</span>
                    <span class="trow-artist" dir="auto">Playlist · {item.uploader}</span>
                  </span>
                  <span></span>
                </button>
              </li>
            {/if}
          {/each}
        </TrackList>
        </div>
      {/if}
    </div>
  {/if}
</ScrollPage>
