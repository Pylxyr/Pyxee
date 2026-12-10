<script lang="ts">
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { player } from '$lib/player.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { messageOf } from '$lib/backend';
  import { formatSpan, songs } from '$lib/format';
  import { Loaded } from '$lib/loaded.svelte';
  import { usePageTint } from '$lib/pagetint.svelte';
  import { SMART_LISTS } from '$lib/smartlists';
  import type { SmartListDto } from '$lib/bindings/SmartListDto';
  import Button from '../components/Button.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import Icon from '../components/Icon.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import ScrollPage from '../components/ScrollPage.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import Sleeve from '../components/Sleeve.svelte';
  import TrackList from '../components/TrackList.svelte';

  // A list made from the listener's own listening (Library -> Playlists). It is worked out again whenever the library
  // changes (a play, a like), so it is never stale; App draws this page again for each list opened.
  const id = nav.smartList;
  const about = id ? SMART_LISTS[id] : null;
  const source = new Loaded<SmartListDto[]>();
  const tracks = $derived(source.data?.find((l) => l.id === id)?.tracks ?? []);
  usePageTint(() => tracks[0]?.thumbnail ?? null);

  $effect(() => {
    void library.revision;
    const b = library.backend;
    if (!id || !b || !library.ready) return;
    void source.load(() => b.smartListsGet());
  });

  const detail = $derived([songs(tracks.length), formatSpan(tracks.reduce((n, t) => n + (t.durationMs ?? 0), 0))].filter(Boolean).join(' · '));

  function play(shuffle: boolean) {
    if (tracks.length === 0) return;
    if (shuffle !== player.state.shuffle) player.toggleShuffle();
    player.playTracks(tracks);
  }

  /** Keeps the list as it is now as a playlist of the listener's own, which then no longer changes by itself. */
  function save() {
    if (!about || tracks.length === 0) return;
    const list = [...tracks];
    nav.namePrompt = {
      title: 'Save as playlist',
      initial: about.title,
      confirm: 'Save',
      run: async (name) => {
        try {
          const made = await library.backend!.playlistCreate(name, list);
          snackbar.push(`Saved “${name.trim()}” with ${songs(list.length)}`, { action: { label: 'Open', run: () => nav.openPlaylist(made) } });
        } catch (e) {
          return Promise.reject(messageOf(e));
        }
      },
    };
  }
</script>

<ScrollPage>
  {#snippet header()}
    <PageHeader title={about?.title ?? 'Playlist'} meta={about?.blurb ?? null} detail={tracks.length ? detail : null}>
      {#snippet lead()}
        {#if id}<Sleeve src={tracks[0]?.thumbnail ?? null} seed={`smart:${id}`} />{/if}
      {/snippet}
      {#snippet actions()}
        <Button variant="primary" disabled={tracks.length === 0} onclick={() => play(false)}><Icon name="play" size={16} fill />Play</Button>
        <Button disabled={tracks.length === 0} onclick={() => play(true)}><Icon name="shuffle" size={16} />Shuffle</Button>
        <Button disabled={tracks.length === 0} onclick={save} title="Keep these songs as a playlist of your own">Save as playlist</Button>
      {/snippet}
    </PageHeader>
  {/snippet}

  {#if source.error && !source.data}
    <div class="notice" role="alert">
      <p class="t-strong">This list could not be made.</p>
      <p class="muted mt-1">{source.error}</p>
    </div>
  {:else if !source.loaded}
    <Skeleton rows={8} />
  {:else if tracks.length === 0}
    <EmptyState icon="music" title="Nothing here yet" text={about?.empty ?? ''} />
  {:else}
    <div data-testid="smart-list">
      <TrackList label={about?.title ?? 'Songs'} {tracks} onplay={(i) => player.playTracks(tracks, i)} />
    </div>
  {/if}
</ScrollPage>
