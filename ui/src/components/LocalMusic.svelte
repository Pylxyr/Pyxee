<script lang="ts">
  import { songs } from '$lib/format';
  import { availability } from '$lib/availability.svelte';
  import { local } from '$lib/local.svelte';
  import { library } from '$lib/library.svelte';
  import { player } from '$lib/player.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { messageOf } from '$lib/backend';
  import { thisDevice } from '$lib/platform.svelte';
  import { Loaded } from '$lib/loaded.svelte';
  import type { TrackDto } from '$lib/bindings/TrackDto';
  import Button from './Button.svelte';
  import EmptyState from './EmptyState.svelte';
  import Icon from './Icon.svelte';
  import Skeleton from './Skeleton.svelte';
  import TrackList from './TrackList.svelte';

  let query = $state('');
  const source = new Loaded<TrackDto[]>();
  const tracks = $derived(source.data ?? []);
  const info = $derived(local.info);

  // The list is read again whenever the folders or the scan result change, and as the filter is typed: a moment after
  // the last key, so typing a word asks once and not once per letter. Anything else (and clearing the box) is at once.
  const TYPING_MS = 150;
  let asked: string | null = null;
  $effect(() => {
    void info.revision;
    const q = query;
    const b = library.backend;
    if (!b) return;
    const load = () => {
      asked = q;
      void source.load(() => b.localTracks(q));
    };
    if (asked === null || q === asked || !q.trim()) {
      load();
      return;
    }
    const timer = setTimeout(load, TYPING_MS);
    return () => clearTimeout(timer);
  });

  // After a scan or a change of folders, the rows look at their files again.
  $effect(() => {
    void info.revision;
    availability.reset();
  });

  const status = $derived(
    info.scanning ? `Reading your folders… ${songs(info.trackCount)} so far` : songs(info.trackCount),
  );
  const empty = $derived(info.folders.length === 0);

  async function addFolder() {
    try {
      await library.backend!.localAddFolder();
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  async function removeFolder(folder: string) {
    try {
      await library.backend!.localRemoveFolder(folder);
      snackbar.push('Folder removed from Pyxee. Your files are untouched.');
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  async function rescan() {
    try {
      await library.backend!.localRescan();
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  // Every matching song, not just the ones the list shows: the backend's list stops at 10,000.
  async function playAll(shuffle: boolean) {
    if (tracks.length === 0) return;
    if (shuffle !== player.state.shuffle) player.toggleShuffle();
    try {
      await library.backend!.localPlayAll(query);
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }
</script>

{#if empty}
  <EmptyState
    icon="music"
    title="Play the music on this PC"
    text="Choose the folders your music is in. Pyxee reads the titles and artists from your MP3, FLAC, Ogg, Opus, M4A, AAC, WAV, AIFF and MKA files and keeps the list up to date."
  />
  <div class="flex justify-center">
    <Button variant="primary" onclick={addFolder}><Icon name="plus" size={18} />Add a folder</Button>
  </div>
{:else}
  <div class="toolbar">
    <Button variant="primary" onclick={addFolder}><Icon name="plus" size={18} />Add a folder</Button>
    <Button onclick={rescan} disabled={info.scanning}>Rescan</Button>
    <span class="muted ml-auto" role="status">{status}</span>
  </div>
  <ul class="my-3 flex flex-col gap-1" aria-label="Music folders">
    {#each info.folders as folder (folder)}
      <li class="flex items-center gap-2">
        <span class="muted min-w-0 flex-1 truncate" title={folder}>{folder}</span>
        {#if info.unreachable.includes(folder)}<span class="accent-text shrink-0">Can't be reached</span>{/if}
        <Button size="sm" variant="quiet" aria-label="Remove {folder}" onclick={() => removeFolder(folder)}><Icon name="close" size={16} /></Button>
      </li>
    {/each}
  </ul>
  {#if info.unreachable.length > 0}
    <p class="notice mb-3" role="status">
      {info.unreachable.length === 1 ? 'This folder' : 'These folders'} can't be reached right now. Is the drive or network location connected?
      Its songs stay in your list, marked as missing, until it is back. If it is gone for good, remove it above.
    </p>
  {/if}
  <input class="field mb-3" type="search" aria-label="Search your songs" placeholder="Search your songs" autocomplete="off" bind:value={query} />
  {#if source.error}<p class="accent-text mb-3" role="alert">{source.error}</p>{/if}
  {#if !source.loaded && !source.error}
    <Skeleton rows={8} />
  {:else if tracks.length === 0}
    <EmptyState
      icon="music"
      title={query.trim() ? 'No matches' : info.scanning ? 'Reading your folders' : 'No songs found'}
      text={query.trim()
        ? `Nothing on ${thisDevice()} matches that.`
        : info.scanning
          ? 'Songs show up here as soon as they are read.'
          : 'These folders hold no MP3, FLAC, Ogg, Opus, M4A, AAC, WAV, AIFF or MKA files yet.'}
    />
  {:else}
    <div class="toolbar">
      <Button variant="primary" onclick={() => playAll(false)}>Play all</Button>
      <Button onclick={() => playAll(true)}>Shuffle</Button>
    </div>
    <TrackList label="Songs on {thisDevice()}" {tracks} onplay={(i) => player.playTracks(tracks, i)} />
  {/if}
{/if}
