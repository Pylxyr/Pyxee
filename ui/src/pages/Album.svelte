<script lang="ts">
  import { library } from '$lib/library.svelte';
  import { local } from '$lib/local.svelte';
  import { nav } from '$lib/nav.svelte';
  import { player } from '$lib/player.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { messageOf, toSearchError } from '$lib/backend';
  import { formatSpan } from '$lib/format';
  import { Loaded } from '$lib/loaded.svelte';
  import { usePageTint } from '$lib/pagetint.svelte';
  import type { AlbumPageDto } from '$lib/bindings/AlbumPageDto';
  import Button from '../components/Button.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import Icon from '../components/Icon.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import ScrollPage from '../components/ScrollPage.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import Sleeve from '../components/Sleeve.svelte';
  import TrackList from '../components/TrackList.svelte';

  // One of Library's albums: the songs of it that are saved or on this device. App draws this page again for each album opened.
  const key = nav.albumKey;
  const source = new Loaded<AlbumPageDto | null>();
  const album = $derived(source.data?.album ?? null);
  const tracks = $derived(source.data?.tracks ?? []);
  usePageTint(() => album?.thumbnail ?? null);

  // Read again when the library or the device's songs change (a song unliked, a file retagged), so the page stays true.
  $effect(() => {
    void library.revision;
    void local.info.revision;
    const b = library.backend;
    if (!key || !b || !library.ready) return;
    void source.load(() => b.libraryAlbum(key));
  });

  const songs = (n: number) => `${n} ${n === 1 ? 'song' : 'songs'}`;
  const meta = $derived(album ? [album.artist, album.year].filter(Boolean).join(' · ') : null);
  const detail = $derived(album ? [songs(album.songCount), formatSpan(album.durationMs)].filter(Boolean).join(' · ') : null);

  function play(shuffle: boolean) {
    if (tracks.length === 0) return;
    if (shuffle !== player.state.shuffle) player.toggleShuffle();
    player.playTracks(tracks);
  }

  // A saved album may hold a few of its songs: the whole release is looked up on YouTube Music by its title and artist.
  let finding = $state(false);
  async function openWhole() {
    if (!album || finding) return;
    finding = true;
    try {
      const found = await library.backend!.albumRelease(album.title, album.artist);
      if (found?.type !== 'album') {
        snackbar.push(`YouTube Music has no album called “${album.title}” by ${album.artist}.`);
        return;
      }
      const id = found.key.slice(found.key.indexOf(':') + 1);
      if (id) nav.openRelease({ id, title: found.title, artist: found.artist, subtitle: found.subtitle, thumbnail: found.thumbnail ?? album.thumbnail });
    } catch (e) {
      snackbar.push(toSearchError(e).message || messageOf(e));
    } finally {
      finding = false;
    }
  }
</script>

<ScrollPage>
  {#snippet header()}
    <PageHeader title={album?.title ?? 'Album'} {meta} {detail}>
      {#snippet lead()}
        {#if album}<Sleeve src={album.thumbnail} seed={album.key} />{/if}
      {/snippet}
      {#snippet actions()}
        <Button variant="primary" disabled={tracks.length === 0} onclick={() => play(false)}><Icon name="play" size={16} fill />Play</Button>
        <Button disabled={tracks.length === 0} onclick={() => play(true)}><Icon name="shuffle" size={16} />Shuffle</Button>
        {#if album?.source === 'saved'}
          <Button disabled={finding} aria-busy={finding} onclick={openWhole} title="Open the whole album on YouTube Music">{finding ? 'Finding the album…' : 'Whole album'}</Button>
        {/if}
      {/snippet}
    </PageHeader>
  {/snippet}

  {#if source.error && !source.data}
    <div class="notice" role="alert">
      <p class="t-strong">This album could not be opened.</p>
      <p class="muted mt-1">{source.error}</p>
    </div>
  {:else if !source.loaded}
    <Skeleton rows={8} />
  {:else if !album || tracks.length === 0}
    <EmptyState icon="library" title="This album is no longer in your library" text="Its songs were unliked, taken out of their playlists or removed from this device." />
  {:else}
    <div data-testid="album-page">
      <TrackList label="Songs on {album.title}" {tracks} onplay={(i) => player.playTracks(tracks, i)} />
    </div>
  {/if}
</ScrollPage>
