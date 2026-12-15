<script lang="ts">
  import { library } from '$lib/library.svelte';
  import { nav, type LibraryTab } from '$lib/nav.svelte';
  import { player } from '$lib/player.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { messageOf } from '$lib/backend';
  import { isAlbumRelease, newPlaylist, openPlaylistMenu } from '$lib/actions';
  import { coverRefresh } from '$lib/coverrefresh.svelte';
  import { importing } from '$lib/importing.svelte';
  import { titleOf, artistOf, count, formatSpan, groupByDay, songs } from '$lib/format';
  import { coverColorsOf } from '$lib/covercolors.svelte';
  import { heroTones } from '$lib/color';
  import { Loaded } from '$lib/loaded.svelte';
  import { reveal } from '$lib/motion';
  import { withKeys } from '$lib/keys';
  import type { HistoryItemDto } from '$lib/bindings/HistoryItemDto';
  import type { SmartListDto } from '$lib/bindings/SmartListDto';
  import { SMART_LISTS } from '$lib/smartlists';
  import type { TrackDto } from '$lib/bindings/TrackDto';
  import Button from '../components/Button.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import Icon from '../components/Icon.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import ScrollPage from '../components/ScrollPage.svelte';
  import SectionHead from '../components/SectionHead.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import Segmented from '../components/Segmented.svelte';
  import Thumb from '../components/Thumb.svelte';
  import TrackRow from '../components/TrackRow.svelte';
  import TrackList from '../components/TrackList.svelte';
  import LocalMusic from '../components/LocalMusic.svelte';
  import LibraryAlbums from '../components/LibraryAlbums.svelte';
  import LibraryArtists from '../components/LibraryArtists.svelte';
  import SavedReleases from '../components/SavedReleases.svelte';
  import TaskProgress from '../components/TaskProgress.svelte';
  import OfflineCache from '../components/OfflineCache.svelte';
  import OfflineKeep from '../components/OfflineKeep.svelte';
  import OfflineStatus from '../components/OfflineStatus.svelte';
  import { LIKED_LIST } from '$lib/offline.svelte';
  import SpotifyImportSheet from '../components/SpotifyImportSheet.svelte';
  import LinkImportSheet from '../components/LinkImportSheet.svelte';

  const tabs: { id: LibraryTab; label: string }[] = [
    { id: 'liked', label: 'Liked songs' },
    { id: 'playlists', label: 'Playlists' },
    { id: 'albums', label: 'Albums' },
    { id: 'artists', label: 'Artists' },
    { id: 'history', label: 'History' },
    { id: 'device', label: 'On this device' },
    { id: 'downloads', label: 'Offline' },
  ];

  // Each tab loads on its own: its own "arrived yet", its own error, and a read that finishes late never replaces a
  // newer one. A failed read keeps what the tab already shows.
  const likedSource = new Loaded<TrackDto[]>();
  const historySource = new Loaded<HistoryItemDto[]>();
  const smartSource = new Loaded<SmartListDto[]>();
  // The lists made from listening that have songs in them (an empty one has nothing to open).
  const smartLists = $derived((smartSource.data ?? []).filter((l) => l.tracks.length > 0));
  const liked = $derived(likedSource.data ?? []);
  let filter = $state('');
  const matches = $derived.by(() => {
    const term = filter.trim().toLocaleLowerCase();
    return term ? liked.filter((t) => [titleOf(t), artistOf(t), t.album?.title ?? '']
      .some((part) => part.toLocaleLowerCase().includes(term))) : liked;
  });
  const history = $derived(historySource.data ?? []);

  // Detail lists reload whenever the library changes (likes, plays, undo, ...).
  $effect(() => {
    void library.revision;
    const b = library.backend;
    if (!b) return;
    if (nav.libraryTab === 'liked') void likedSource.load(() => b.likedGet());
    if (nav.libraryTab === 'history') void historySource.load(() => b.historyGet(300));
    if (nav.libraryTab === 'playlists') void smartSource.load(() => b.smartListsGet());
  });

  const days = $derived(groupByDay(history, (h) => h.playedAt, Date.now()));
  // History reads as a diary: each play is stamped with the time of day it happened.
  const clock = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' });

  // Liked songs open on a crate: the newest likes fanned out like sleeves, the band washed in the top one's colour.
  const crate = $derived(liked.slice(0, 4));
  const likedSpan = $derived(formatSpan(liked.reduce((sum, t) => sum + (t.durationMs ?? 0), 0)));
  const crateColors = coverColorsOf(() => liked[0]?.thumbnail ?? null);
  const crateTone = $derived(crateColors.value ? heroTones(crateColors.value).a : null);

  let spotifyOpen = $state(false);
  let linkOpen = $state(false);

  /**
   * Reads a playlist file or a song list chosen in the system's dialog into a new playlist, and opens it. A song list
   * (CSV, M3U, text) is matched song by song on YouTube Music, which takes a while for a long one. Closing the dialog
   * does nothing.
   */
  async function importPlaylist() {
    try {
      const made = await importing.run(() => library.backend!.playlistImport());
      if (!made) return;
      const left = made.skipped > 0 ? ` ${made.skipped} could not be found or used.` : '';
      const stopped = made.stopped ? ` It stopped early: ${made.stopped}` : '';
      importing.announce(made, `Imported “${made.name}” with ${songs(made.songs)}.${left}${stopped}`);
      nav.openPlaylist(made.id);
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  const refreshingCovers = $derived(coverRefresh.running);
  const refreshCovers = () => void coverRefresh.run();

  async function clearHistory() {
    try {
      const token = await library.backend!.historyClear();
      snackbar.push('History cleared', { action: { label: 'Undo', run: () => void library.backend!.historyUndoClear(token).catch((e) => snackbar.push(messageOf(e))) } });
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  function playAll(shuffle: boolean) {
    if (liked.length === 0) return;
    if (shuffle !== player.state.shuffle) player.toggleShuffle();
    player.playTracks(liked, 0);
  }
</script>

<ScrollPage>
  {#snippet header()}
    <PageHeader title="Library" inline>
      <Segmented items={tabs} value={nav.libraryTab} onselect={(id) => (nav.libraryTab = id)} label="Library sections" />
    </PageHeader>
  {/snippet}

  <!-- Long jobs show how far they are on every tab, so leaving the tab that started one does not hide it. -->
  {#if coverRefresh.running}
    <TaskProgress class="mb-4" label="Refreshing covers and albums" done={coverRefresh.progress?.done} total={coverRefresh.progress?.total ?? null} testid="cover-progress" />
  {/if}
  {#if importing.progress}
    <TaskProgress class="mb-4" label="Finding the playlist's songs on YouTube Music" done={importing.progress.done} total={importing.progress.total} testid="import-progress" />
    <Button size="sm" onclick={() => void importing.cancel()}>Stop matching</Button>
  {/if}

  {#if nav.libraryTab === 'liked'}
    {#if likedSource.error}<p class="accent-text mb-3" role="alert">{likedSource.error}</p>{/if}
    {#if !likedSource.loaded && !likedSource.error}
      <Skeleton rows={8} />
    {:else if liked.length === 0}
      <EmptyState icon="heart" title="No liked songs yet" text="Tap the heart on a song and it will show up here." />
    {:else}
      <div class="crate" style:--crate={crateTone} data-tinted={crateTone ? '' : undefined}>
        <div class="crate-fan" aria-hidden="true" style:--n={crate.length}>
          {#each crate as t, i (t.key)}
            <span class="crate-sleeve" style:--i={i}><Thumb src={t.thumbnail} seed={t.key} size={160} fill rounded="r-sm" /></span>
          {/each}
        </div>
        <div class="crate-text min-w-0">
          <p class="crate-count nums">{songs(liked.length)}{#if likedSpan}<span class="muted">{` · ${likedSpan}`}</span>{/if}</p>
          <div class="toolbar">
            <Button variant="primary" onclick={() => playAll(false)}><Icon name="play" size={16} fill />Play all</Button>
            <Button onclick={() => playAll(true)}><Icon name="shuffle" size={16} />Shuffle</Button>
            <OfflineKeep list={LIKED_LIST} name="Liked songs" />
            <Button class="ml-auto" onclick={refreshCovers} disabled={refreshingCovers} aria-busy={refreshingCovers} title="Give every saved song the cover of the artist's own release, and find its album">{refreshingCovers ? 'Refreshing covers…' : 'Refresh covers'}</Button>
          </div>
        </div>
      </div>
      <OfflineStatus class="mb-3" list={LIKED_LIST} />
      <div class="liked-filter">
        <input type="search" class="field" bind:value={filter} aria-label="Filter liked songs" placeholder="Filter by song, artist or album" />
        {#if filter}
          <span class="muted nums" role="status">{songs(matches.length)}</span>
          <Button size="sm" onclick={() => (filter = '')}>Reset filter</Button>
        {/if}
      </div>
      {#if matches.length}
        <TrackList label="Liked songs" tracks={matches} onplay={(i) => player.playTracks(matches, i)} />
      {:else}
        <p class="muted py-4">No liked songs match this filter.</p>
      {/if}
    {/if}
  {:else if nav.libraryTab === 'playlists'}
    <div class="toolbar">
      <Button variant="primary" onclick={newPlaylist}><Icon name="plus" size={18} />New playlist</Button>
      <Button onclick={importPlaylist} disabled={importing.running}>{importing.progress ? `Matching ${importing.progress.done} of ${importing.progress.total}…` : 'Import playlist'}</Button>
      <Button onclick={() => (linkOpen = true)} disabled={importing.running}>From a link</Button>
      <Button onclick={() => (spotifyOpen = true)} disabled={importing.running}>From Spotify</Button>
    </div>
    <LinkImportSheet open={linkOpen} onclose={() => (linkOpen = false)} onspotify={() => (spotifyOpen = true)} />
    <SpotifyImportSheet open={spotifyOpen} onclose={() => (spotifyOpen = false)} />
    {#if smartLists.length > 0}
      <SectionHead>Made from your listening</SectionHead>
      <ul class="cover-grid" aria-label="Made from your listening">
        {#each smartLists as l (l.id)}
          <li use:reveal>
            <button class="cover-tile" onclick={() => nav.openSmartList(l.id)}>
              <span class="cover-art block"><Thumb src={l.tracks[0]?.thumbnail ?? null} seed={`smart:${l.id}`} size={160} fill rounded="r-sm" /></span>
              <span class="trow-title mt-2 block">{SMART_LISTS[l.id].title}</span>
              <span class="trow-artist block">{songs(l.tracks.length)}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
    <SavedReleases kind="playlists" />
    {#if library.playlists.length > 0 && (smartLists.length > 0 || library.savedReleases.some((r) => !isAlbumRelease(r.id)))}<SectionHead>Your playlists</SectionHead>{/if}
    {#if library.playlists.length === 0}
      <EmptyState icon="library" title="No playlists yet" text="Create one here, or choose Add to playlist on any song. You can also save your queue." />
    {:else}
      <ul class="cover-grid mt-4" aria-label="Playlists">
        {#each library.playlists as p (p.id)}
          <li class="pl-tile" use:reveal oncontextmenu={(e) => openPlaylistMenu(p, { event: e })}>
            <button class="cover-tile" onclick={() => nav.openPlaylist(p.id)}>
              <span class="cover-art block"><Thumb src={p.thumbnail} seed={`pl:${p.id}`} size={160} fill rounded="r-sm" /></span>
              <span class="trow-title mt-2 block" dir="auto">{p.name}</span>
              <span class="trow-artist block">{songs(p.trackCount)}</span>
            </button>
            <button class="pl-more" aria-label="More options for {p.name}" title="More options" onclick={(e) => openPlaylistMenu(p, { button: e.currentTarget })}><Icon name="more" size={18} /></button>
          </li>
        {/each}
      </ul>
    {/if}
  {:else if nav.libraryTab === 'albums'}
    <SavedReleases kind="albums" />
    {#if library.savedReleases.some((r) => isAlbumRelease(r.id))}<SectionHead>From your songs</SectionHead>{/if}
    <LibraryAlbums onrefresh={refreshCovers} refreshing={refreshingCovers} />
  {:else if nav.libraryTab === 'artists'}
    <LibraryArtists />
  {:else if nav.libraryTab === 'history'}
    {#if historySource.error}<p class="accent-text mb-3" role="alert">{historySource.error}</p>{/if}
    {#if !historySource.loaded && !historySource.error}
      <Skeleton rows={8} />
    {:else if history.length === 0}
      <EmptyState icon="music" title="No history yet" text="Songs you listen to for a while are listed here." />
    {:else}
      <div class="toolbar">
        <span class="muted">{count(library.snapshot.historyCount, 'play')}</span>
        <Button onclick={() => nav.openYear(new Date().getFullYear())}><Icon name="chart" size={16} />Your year in music</Button>
        <Button class="ml-auto" onclick={refreshCovers} disabled={refreshingCovers} aria-busy={refreshingCovers} title="Give every saved song the cover of the artist's own release, and find its album">{refreshingCovers ? 'Refreshing covers…' : 'Refresh covers'}</Button>
        <Button onclick={clearHistory}>Clear history</Button>
      </div>
      <div class="diary">
        {#each days as g, gi (g.label)}
          <SectionHead count={count(g.items.length, 'play')}>{g.label}</SectionHead>
          {@const dayRows = withKeys(g.items, (h) => `${h.playedAt}-${h.track.key}`)}
          <TrackList label="Played {g.label}" head={gi === 0} select={dayRows.map((r) => ({ key: r.key, track: r.item.track }))}>
            {#each dayRows as r (r.key)}
              <TrackRow track={r.item.track} selectKey={r.key} stamp={clock.format(r.item.playedAt)} onplay={() => player.playTracks([r.item.track])} />
            {/each}
          </TrackList>
        {/each}
      </div>
    {/if}
  {:else if nav.libraryTab === 'device'}
    <LocalMusic />
  {:else}
    <OfflineCache />
  {/if}
</ScrollPage>

<style>
  .crate {
    display: grid;
    grid-template-columns: 200px minmax(0, 1fr);
    align-items: center;
    gap: 28px;
    margin-bottom: 20px;
    padding: 20px 24px;
    border-radius: var(--r-lg);
    background: var(--surface-2);
  }
  .crate[data-tinted] {
    background: linear-gradient(110deg, color-mix(in oklab, var(--crate) 30%, var(--surface-2)), var(--surface-2) 70%);
  }
  /* Sleeves fanned from a common corner; a hover spreads them a little further (a transition, so it plays once). */
  .crate-fan {
    position: relative;
    height: 132px;
  }
  .crate-sleeve {
    position: absolute;
    left: calc(var(--i) * 22px);
    bottom: 0;
    width: 120px;
    aspect-ratio: 1;
    z-index: calc(10 - var(--i));
    border-radius: var(--r-sm);
    box-shadow: 0 8px 22px -10px rgb(0 0 0 / 0.45);
    transform: rotate(calc((var(--i) - (var(--n) - 1) / 2) * 5deg));
    transform-origin: 50% 120%;
    transition: transform var(--dur-base) var(--ease-out), left var(--dur-base) var(--ease-out);
  }
  .crate:hover .crate-sleeve {
    left: calc(var(--i) * 26px);
    transform: rotate(calc((var(--i) - (var(--n) - 1) / 2) * 8deg));
  }
  .crate-count {
    font-size: 20px;
    font-weight: 600;
  }
  .crate-text .toolbar {
    margin-top: 12px;
  }
  .diary {
    --trow-idx: 64px;
  }
  /* A playlist tile's "More" button sits on the cover's corner: shown on hover or focus with a mouse, always on touch. */
  .pl-tile {
    position: relative;
  }
  .pl-more {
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
  .pl-tile:hover .pl-more,
  .pl-more:focus-visible {
    opacity: 1;
  }
  @media (pointer: coarse) {
    .pl-more {
      opacity: 1;
    }
  }
  .diary :global(.trow-stamp) {
    font-size: 12px;
    color: var(--muted);
  }
  @media (max-width: 599px) {
    .crate {
      grid-template-columns: 120px minmax(0, 1fr);
      gap: 16px;
      padding: 16px;
    }
    .crate-fan {
      height: 88px;
    }
    .crate-sleeve {
      width: 76px;
      left: calc(var(--i) * 12px);
    }
    .crate:hover .crate-sleeve {
      left: calc(var(--i) * 14px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .crate-sleeve {
      transition: none;
    }
  }
</style>
