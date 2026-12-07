<script lang="ts">
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { player } from '$lib/player.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { searchArtist } from '$lib/actions';
  import { playStation, playWithRelated } from '$lib/radio';
  import { messageOf, toSearchError } from '$lib/backend';
  import { Loaded } from '$lib/loaded.svelte';
  import type { ArtistDto } from '$lib/bindings/ArtistDto';
  import type { PlaylistCoverDto } from '$lib/bindings/PlaylistCoverDto';
  import Button from '../components/Button.svelte';
  import Icon from '../components/Icon.svelte';
  import CoverGrid from '../components/CoverGrid.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import PlaylistGrid from '../components/PlaylistGrid.svelte';
  import ScrollPage from '../components/ScrollPage.svelte';
  import SectionHead from '../components/SectionHead.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import Thumb from '../components/Thumb.svelte';
  import RankChart from '../components/RankChart.svelte';
  import { usePageTint } from '$lib/pagetint.svelte';

  // The page is made for one artist (App draws it again, from scratch, when another is opened). When only the name is
  // known the id is looked up first; a name YouTube Music has no artist for shows that name's songs in a search instead.
  const target = nav.artist;
  const name = target?.name ?? '';
  const source = new Loaded<ArtistDto | null>();
  const page = $derived(source.data);
  let id = $state(target?.id ?? null);
  let started = false;

  async function read(): Promise<ArtistDto | null> {
    const backend = library.backend!;
    try {
      if (id === null) {
        const found = await backend.artistFind(name);
        if (found === null) return null;
        id = found;
      }
      return await backend.artistGet(id);
    } catch (e) {
      // The backend rejects with a typed error; the page shows its sentence.
      throw new Error(toSearchError(e).message || messageOf(e));
    }
  }

  const load = () => source.load(read);

  $effect(() => {
    if (started || !library.backend || !library.ready) return;
    started = true;
    void load();
  });

  // No artist of that name: the search the app used before artist pages is what is left.
  const noArtist = $derived(source.loaded && !page);
  $effect(() => {
    if (noArtist && nav.route === 'artist') searchArtist(name);
  });

  const top = $derived(page?.top ?? []);
  // The page takes its tint from the artist's own picture (their first top song's cover without one).
  usePageTint(() => page?.banner ?? top[0]?.thumbnail ?? null);

  function play(shuffle: boolean) {
    if (top.length === 0) return;
    if (shuffle !== player.state.shuffle) player.toggleShuffle();
    player.playTracks(top);
  }

  /**
   * Mix: the artist's own station when YouTube Music offers one; else (or when it cannot be had) a radio from their
   * first top song, the same radio "Start radio" makes.
   */
  function mix() {
    const first = top[0];
    if (page?.station) void playStation(page.station, `${page.name} mix`, first);
    else if (first) void playWithRelated(first);
  }
  const canMix = $derived(!!page?.station || top.length > 0);

  /** An album, single or EP (its id is the release's own playlist) opens a page of its songs; other playlists play. */
  const isRelease = (p: PlaylistCoverDto) => p.id.startsWith('OLAK');

  let opening = $state<string | null>(null);
  async function playPlaylist(p: PlaylistCoverDto) {
    if (isRelease(p)) return nav.openRelease({ ...p, artist: page?.name ?? name });
    const backend = library.backend;
    if (!backend || opening) return;
    opening = p.id;
    try {
      const tracks = await backend.playlistTracksGet(p.id);
      if (tracks.length === 0) snackbar.push(`${p.title} has nothing to play right now`);
      else player.playTracks(tracks, 0);
    } catch (e) {
      snackbar.push(toSearchError(e).message || messageOf(e));
    } finally {
      opening = null;
    }
  }

  let aboutOpen = $state(false);
</script>

<ScrollPage>
  {#snippet header()}
    <PageHeader title={page?.name ?? name} meta={page?.audience ?? null}>
      {#snippet actions()}
        {#if page}
          <Button variant="primary" disabled={top.length === 0} onclick={() => play(false)}>Play</Button>
          <Button disabled={top.length === 0} onclick={() => play(true)}>Shuffle</Button>
          <Button disabled={!canMix} onclick={mix}><Icon name="radio" size={16} />Mix</Button>
        {/if}
      {/snippet}
    </PageHeader>
  {/snippet}

  {#if source.error && !page}
    <div class="notice" role="alert">
      <p class="t-strong">{name}'s page could not be opened.</p>
      <p class="muted mt-1">{source.error}</p>
      <Button class="mt-3" variant="primary" onclick={() => void load()}>Try again</Button>
      <Button class="mt-3 ml-2" onclick={() => searchArtist(name)}>Search their songs instead</Button>
    </div>
  {:else if !page}
    <Skeleton rows={8} />
  {:else}
    <div class="shelves" data-testid="artist-page">
      {#if page.banner}
        <!-- The whole picture, never cropped: its own blurred copy fills the sides when the page is wider than the picture. -->
        <div class="artist-banner" data-testid="artist-banner">
          <img class="artist-banner-fill" src={page.banner} alt="" aria-hidden="true" loading="lazy" decoding="async" referrerpolicy="no-referrer" />
          <img class="artist-banner-art" src={page.banner} alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer" />
        </div>
      {/if}

      {#if top.length > 0}
        <SectionHead count={top.length}>Top songs</SectionHead>
        <RankChart label="Top songs by {page.name}" tracks={top} onplay={(i) => player.playTracks(top, i)} />
      {/if}

      {#each page.shelves as shelf (shelf.id)}
        {#if shelf.kind === 'playlists'}
          <SectionHead count={shelf.playlists.length}>{shelf.title}</SectionHead>
          <PlaylistGrid label={shelf.title} playlists={shelf.playlists} busy={opening} opens={isRelease} onplay={playPlaylist} />
        {:else if shelf.kind === 'songs'}
          <SectionHead count={shelf.tracks.length}>{shelf.title}</SectionHead>
          <CoverGrid label={shelf.title} tracks={shelf.tracks} onplay={(i) => player.playTracks(shelf.tracks, i)} />
        {/if}
      {/each}

      {#if page.similar.length > 0}
        <SectionHead count={page.similar.length}>Fans might also like</SectionHead>
        <ul class="cover-grid" aria-label="Similar artists">
          {#each page.similar as a (a.id)}
            <li>
              <button class="cover-tile" aria-label="Open {a.name}" onclick={() => nav.openArtist(a.name, a.id)}>
                <span class="cover-art block" style="border-radius:50%">
                  <Thumb src={a.thumbnail} seed={a.id} size={160} fill rounded="r-full" />
                </span>
                <span class="trow-title mt-2 block">{a.name}</span>
                {#if a.subtitle}<span class="trow-artist block">{a.subtitle}</span>{/if}
              </button>
            </li>
          {/each}
        </ul>
      {/if}

      {#if page.about}
        <SectionHead>About</SectionHead>
        <p class="artist-about" data-open={aboutOpen} data-testid="artist-about">{page.about}</p>
        {#if page.about.length > 280 || page.about.split('\n').length > 4}
        <button class="btn-link mt-2" aria-expanded={aboutOpen} onclick={() => (aboutOpen = !aboutOpen)}>{aboutOpen ? 'Show less' : 'Show more'}</button>
        {/if}
      {/if}
    </div>
  {/if}
</ScrollPage>

<style>
  .artist-banner {
    position: relative;
    display: flex;
    min-height: 200px;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    border-radius: var(--r-md);
    margin-bottom: 8px;
  }
  .artist-banner-fill {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    filter: blur(28px) saturate(1.2);
    transform: scale(1.25);
    opacity: 0.85;
  }
  .artist-banner-art {
    position: relative;
    display: block;
    width: auto;
    height: auto;
    max-width: 100%;
    max-height: 420px;
  }
  .artist-about {
    white-space: pre-line;
    max-width: 70ch;
    overflow: hidden;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 4;
    line-clamp: 4;
  }
  .artist-about[data-open='true'] {
    display: block;
    -webkit-line-clamp: unset;
    line-clamp: unset;
  }
</style>
