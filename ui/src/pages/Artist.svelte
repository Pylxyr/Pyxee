<script lang="ts">
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { player } from '$lib/player.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { findArtists } from '$lib/actions';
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
  import { measure } from '$lib/measure';

  // The page is made for one artist (App draws it again, from scratch, when another is opened). When only the name is
  // known the id is looked up first; a name YouTube Music has no artist for shows the artists a search finds
  // for it instead, never a search for songs (whose titles may only share the name).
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

  // No artist of that name: the artists a search finds for it, each opening its own page.
  const noArtist = $derived(source.loaded && !page);
  $effect(() => {
    if (noArtist && nav.route === 'artist') void findArtists(name);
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
  // A picture the image service refuses is not left as an empty box: the About text takes the row by itself.
  let bannerFailed = $state(false);
  const banner = $derived(page?.banner && !bannerFailed ? page.banner : null);
  // Without About text the top songs take its place beside the picture, so the picture does not stand alone in a row.
  const topBeside = $derived(!!banner && !page?.about && top.length > 0);
  // Beside the picture, the top songs take exactly its height: their heading level with its top, their last row with its
  // bottom. Only while they are beside it: when the row is too narrow, the songs go under the picture at their own size.
  let introW = $state(0);
  let bannerW = $state(0);
  let bannerH = $state(0);
  let headH = $state(0);
  /** The text column's flex basis and the gap between it and the picture (see `.artist-intro`). */
  const TEXT_MIN = 280;
  const GAP = 28;
  const beside = $derived(bannerW > 0 && introW >= bannerW + GAP + TEXT_MIN);
  const topFit = $derived(topBeside && beside && bannerH > headH ? bannerH - headH : null);
  const longAbout = $derived(!!page?.about && (page.about.length > 280 || page.about.split('\n').length > 4));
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
      <Button class="mt-3 ml-2" onclick={() => void findArtists(name)}>Search for the artist instead</Button>
    </div>
  {:else if !page}
    <Skeleton rows={8} />
  {:else}
    <div class="shelves" data-testid="artist-page">
      {#if banner || page.about}
        <!-- The artist's picture (whole, never cropped, at a bounded size) with their About text, or else their top songs, beside it. -->
        <section class="artist-intro" use:measure={(w) => (introW = w)} aria-label={page.about ? `About ${page.name}` : page.name}>
          {#if banner}
            <figure class="artist-banner" data-testid="artist-banner" use:measure={(w, h) => { bannerW = w; bannerH = h; }}>
              <img class="artist-banner-art" src={banner} alt="" decoding="async" referrerpolicy="no-referrer" onerror={() => (bannerFailed = true)} />
            </figure>
          {/if}
          {#if page.about}
            <div class="artist-intro-text">
              <h2 class="t-strong">About</h2>
              <p class="artist-about mt-2" data-open={aboutOpen} data-testid="artist-about">{page.about}</p>
              {#if longAbout}
                <button class="btn-link mt-2" aria-expanded={aboutOpen} onclick={() => (aboutOpen = !aboutOpen)}>{aboutOpen ? 'Show less' : 'Show more'}</button>
              {/if}
            </div>
          {:else if topBeside}
            <div class="artist-intro-text artist-intro-top" data-fit={topFit !== null ? '' : undefined}>
              <div use:measure={(_, h) => (headH = h)}><SectionHead count={top.length}>Top songs</SectionHead></div>
              <RankChart label="Top songs by {page.name}" tracks={top} fit={topFit} onplay={(i) => player.playTracks(top, i)} />
            </div>
          {/if}
        </section>
      {/if}

      {#if top.length > 0 && !topBeside}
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

    </div>
  {/if}
</ScrollPage>

<style>
  /* Picture and About side by side; when the row is too narrow for both, the text goes under the picture. */
  .artist-intro {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 16px 28px;
    margin-bottom: 8px;
  }
  .artist-banner {
    flex: 0 1 auto;
    margin: 0;
    max-width: min(100%, 480px);
  }
  .artist-banner-art {
    display: block;
    width: auto;
    height: auto;
    max-width: 100%;
    max-height: 280px;
    border-radius: var(--r-md);
  }
  .artist-intro-text {
    flex: 1 1 280px;
    min-width: 0;
  }
  /* Beside the picture the heading starts level with it (no section gap above), and sits close to the songs. */
  .artist-intro-top[data-fit] :global(.section-head) {
    margin: 0;
    padding-bottom: 10px;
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
