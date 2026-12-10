<script lang="ts">
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { player } from '$lib/player.svelte';
  import { messageOf, toSearchError } from '$lib/backend';
  import { Loaded } from '$lib/loaded.svelte';
  import { playStation } from '$lib/radio';
  import { toggleSavedRelease } from '$lib/actions';
  import type { TrackDto } from '$lib/bindings/TrackDto';
  import Button from '../components/Button.svelte';
  import Icon from '../components/Icon.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import ScrollPage from '../components/ScrollPage.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import Sleeve from '../components/Sleeve.svelte';
  import { usePageTint } from '$lib/pagetint.svelte';
  import TrackList from '../components/TrackList.svelte';

  // An album, single or EP (from an artist page or an album search result), or a playlist from search. App draws this page again, from scratch, for each release opened.
  const release = nav.release;
  const source = new Loaded<TrackDto[]>();
  const tracks = $derived(source.data ?? []);
  let started = false;
  // The page takes its tint from the cover.
  usePageTint(() => release?.thumbnail ?? null);

  const load = () =>
    source.load(async () => {
      try {
        return await library.backend!.playlistTracksGet(release!.id);
      } catch (e) {
        throw new Error(toSearchError(e).message || messageOf(e));
      }
    });

  $effect(() => {
    if (started || !release || !library.backend || !library.ready) return;
    started = true;
    void load();
  });

  function play(shuffle: boolean) {
    if (tracks.length === 0) return;
    if (shuffle !== player.state.shuffle) player.toggleShuffle();
    player.playTracks(tracks);
  }
</script>

<ScrollPage>
  {#snippet header()}
    <PageHeader title={release?.title ?? 'Release'} meta={release ? [release.artist, release.subtitle].filter(Boolean).join(' · ') : null}>
      {#snippet lead()}
        {#if release}<Sleeve src={release.thumbnail} seed={release.id} />{/if}
      {/snippet}
      {#snippet actions()}
        <Button variant="primary" disabled={tracks.length === 0} onclick={() => play(false)}>Play</Button>
        <Button disabled={tracks.length === 0} onclick={() => play(true)}>Shuffle</Button>
        {#if release}
          {@const saved = library.isSaved(release.id)}
          <Button aria-pressed={saved} onclick={() => release && void toggleSavedRelease(release)} title={saved ? 'Take it out of your library' : 'Keep it in your library'}><Icon name={saved ? 'check' : 'plus'} size={16} />{saved ? 'Saved' : 'Save'}</Button>
        {/if}
        <!-- Songs like this release's, from YouTube Music's radio of it; its first song starts a radio when there is none. -->
        <Button disabled={!release} onclick={() => release && void playStation(release.id, `${release.title} radio`, tracks[0])}><Icon name="radio" size={16} />Radio</Button>
      {/snippet}
    </PageHeader>
  {/snippet}

  {#if source.error && !source.data}
    <div class="notice" role="alert">
      <p class="t-strong">This release could not be opened.</p>
      <p class="muted mt-1">{source.error}</p>
      <Button class="mt-3" variant="primary" onclick={() => void load()}>Try again</Button>
    </div>
  {:else if !source.loaded}
    <Skeleton rows={8} />
  {:else if tracks.length === 0}
    <EmptyState icon="library" title="Nothing to play here" text="YouTube Music lists no songs for this release right now." />
  {:else}
    <div data-testid="release-page">
      <TrackList label="Songs on {release?.title}" {tracks} onplay={(i) => player.playTracks(tracks, i)} />
    </div>
  {/if}
</ScrollPage>
