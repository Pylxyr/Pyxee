<script lang="ts">
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { player } from '$lib/player.svelte';
  import { playPick, playStation } from '$lib/radio';
  import { explore } from '$lib/explore.svelte';
  import { messageOf, toSearchError } from '$lib/backend';
  import { snackbar } from '$lib/snackbar.svelte';
  import type { GenreDto } from '$lib/bindings/GenreDto';
  import type { PlaylistCoverDto } from '$lib/bindings/PlaylistCoverDto';
  import type { ExploreShelfDto } from '$lib/bindings/ExploreShelfDto';
  import ArtistRanks from '../components/ArtistRanks.svelte';
  import Button from '../components/Button.svelte';
  import CoverGrid from '../components/CoverGrid.svelte';
  import GenreChips from '../components/GenreChips.svelte';
  import PlaylistGrid from '../components/PlaylistGrid.svelte';
  import TuneIn from '../components/TuneIn.svelte';
  import Icon from '../components/Icon.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import ScrollPage from '../components/ScrollPage.svelte';
  import SectionHead from '../components/SectionHead.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import TrackList from '../components/TrackList.svelte';

  // Loaded once per session (every shelf is a request to YouTube); Refresh asks again.
  $effect(() => {
    const backend = library.backend;
    if (backend && library.ready) void explore.ensure(backend);
  });

  function pickGenre(genre: GenreDto | null) {
    const backend = library.backend;
    if (backend) void explore.selectGenre(backend, genre);
  }

  function openCharts(country?: string) {
    const backend = library.backend;
    if (backend) void explore.openCharts(backend, country);
  }

  // A playlist cover plays the playlist: its songs are fetched first (one request), then queued from the top.
  let opening = $state<string | null>(null);
  async function playPlaylist(playlist: PlaylistCoverDto) {
    const backend = library.backend;
    if (!backend || opening) return;
    opening = playlist.id;
    try {
      const tracks = await backend.playlistTracksGet(playlist.id);
      if (tracks.length === 0) snackbar.push(`${playlist.title} has nothing to play right now`);
      else player.playTracks(tracks, 0);
    } catch (e) {
      snackbar.push(toSearchError(e).message || messageOf(e));
    } finally {
      opening = null;
    }
  }
</script>

{#snippet shelves(list: ExploreShelfDto[])}
  {#each list as shelf (shelf.id)}
    {#if shelf.kind === 'playlists'}
      <SectionHead count={shelf.playlists.length}>{shelf.title}</SectionHead>
      <PlaylistGrid label={shelf.title} playlists={shelf.playlists} busy={opening} onplay={playPlaylist} />
    {:else if shelf.kind === 'songs'}
      <SectionHead count={shelf.tracks.length}>
        {shelf.title}
        {#snippet actions()}
          <Button variant="primary" size="sm" aria-label="Play {shelf.title}" onclick={() => player.playTracks(shelf.tracks, 0)}>Play all</Button>
        {/snippet}
      </SectionHead>
      <CoverGrid label={shelf.title} tracks={shelf.tracks} onplay={(i) => void playPick(shelf.tracks, i)} />
    {:else if shelf.kind === 'artists'}
      <SectionHead count={shelf.artists.length}>{shelf.title}</SectionHead>
      <ArtistRanks
        label={shelf.title}
        artists={shelf.artists}
        onopen={(a) => nav.openArtist(a.name, a.id)}
        onmix={(a) => void playStation(a.station, `${a.name} mix`)}
      />
    {/if}
  {/each}
{/snippet}

<ScrollPage>
  {#snippet header()}
    <PageHeader title="Explore">
      {#snippet actions()}
        <Button disabled={explore.status === 'loading'} onclick={() => explore.refresh()}><Icon name="repeat" size={16} />Refresh</Button>
      {/snippet}
    </PageHeader>
  {/snippet}

  <div class="shelves">
  <!-- Without genres (the list failed) the row still offers the Charts. -->
  {#if explore.genres.length > 0 || explore.genresStatus === 'ready' || explore.genresStatus === 'error'}
    <GenreChips genres={explore.genres} selected={explore.selectedGenre} charts={explore.chartsOpen} onselect={pickGenre} oncharts={() => openCharts()} />
  {/if}

  {#if explore.chartsOpen}
    <div class="charts-bar">
      <label class="charts-country">
        <span class="muted">Country</span>
        <select
          class="field"
          aria-label="Charts country"
          value={explore.charts?.country?.code ?? explore.chartsCountry ?? ''}
          disabled={!explore.charts || explore.charts.countries.length === 0}
          onchange={(e) => openCharts(e.currentTarget.value)}
        >
          {#if !explore.charts}<option value="">…</option>{/if}
          {#each explore.charts?.countries ?? [] as c (c.code)}
            <option value={c.code}>{c.name}</option>
          {/each}
        </select>
      </label>
    </div>
    {#if explore.chartsStatus === 'loading'}
      <div class="mt-8"><Skeleton rows={4} /></div>
    {:else if explore.chartsStatus === 'error'}
      <p class="notice mt-8" role="status">
        Couldn't load the charts. {explore.chartsError}
        <button class="btn-link ml-2" onclick={() => library.backend && explore.retryCharts(library.backend)}>Try again</button>
      </p>
    {:else if explore.charts && explore.charts.shelves.length === 0}
      <p class="muted mt-8">YouTube Music has no charts listed for {explore.charts.country?.name ?? 'this country'} right now.</p>
    {:else if explore.charts}
      {@render shelves(explore.charts.shelves)}
    {/if}
  {:else if explore.selectedGenre}
    {#if explore.genreStatus === 'loading'}
      <div class="mt-8"><Skeleton rows={4} /></div>
    {:else if explore.genreStatus === 'error'}
      <p class="notice mt-8" role="status">
        Couldn't load {explore.selectedGenre.title}. {explore.genreError}
        <button class="btn-link ml-2" onclick={() => library.backend && explore.retryGenre(library.backend)}>Try again</button>
      </p>
    {:else if explore.genreShelves.length === 0}
      <p class="muted mt-8">YouTube Music has nothing listed for {explore.selectedGenre.title} right now.</p>
    {/if}

    {@render shelves(explore.genreShelves)}
  {:else}
    <TuneIn />
    {#each explore.shelves as shelf (shelf.id)}
      <SectionHead count={shelf.status === 'ready' ? shelf.tracks.length : null}>
        {shelf.title}
        {#snippet actions()}
          {#if shelf.status === 'ready' && shelf.tracks.length > 0}
            <Button variant="primary" size="sm" aria-label="Play {shelf.title}" onclick={() => player.playTracks(shelf.tracks, 0)}>Play all</Button>
          {/if}
        {/snippet}
      </SectionHead>
      {#if shelf.status === 'loading'}
        <Skeleton rows={3} />
      {:else if shelf.status === 'error'}
        <p class="notice" role="status">
          Couldn't load this shelf. {shelf.error}
          <button class="btn-link ml-2" onclick={() => explore.refresh()}>Try again</button>
        </p>
      {:else if shelf.tracks.length === 0}
        <p class="muted">Nothing new to suggest here yet.</p>
      {:else}
        <TrackList label={shelf.title} tracks={shelf.tracks} onplay={(i) => void playPick(shelf.tracks, i)} />
      {/if}
    {/each}

    {#if explore.status === 'ready' && explore.noSeeds}
      <p class="notice muted mt-8">
        Like a few songs or play something and Explore will add shelves of similar music here.
      </p>
    {/if}
  {/if}
  </div>
</ScrollPage>

<style>
  .charts-bar {
    display: flex;
    justify-content: flex-end;
    margin-top: 16px;
  }
  .charts-country {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
</style>
