<script lang="ts">
  import { availability } from '$lib/availability.svelte';
  import { local } from '$lib/local.svelte';
  import { library } from '$lib/library.svelte';
  import { player } from '$lib/player.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { messageOf } from '$lib/backend';
  import { isPhone, thisDevice } from '$lib/platform.svelte';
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

  // The list is read again whenever the folders or the scan result change, and as the filter is typed.
  $effect(() => {
    void info.revision;
    const q = query;
    const b = library.backend;
    if (!b) return;
    void source.load(() => b.localTracks(q));
  });

  // After a scan or a change of folders, the rows look at their files again.
  $effect(() => {
    void info.revision;
    availability.reset();
  });

  const songs = (n: number) => `${n} ${n === 1 ? 'song' : 'songs'}`;
  const status = $derived(
    info.scanning ? `${isPhone() ? 'Reading your music' : 'Reading your folders'}… ${songs(info.trackCount)} so far` : songs(info.trackCount),
  );
  // Android: the phone's own music (with the permission) and files added from the system's picker, instead of folders.
  const phone = $derived(isPhone());
  const allowed = $derived(info.musicAccess === 'granted');
  const empty = $derived(phone ? !allowed && info.picked.length === 0 : info.folders.length === 0);

  async function allowMusic() {
    try {
      const after = await library.backend!.localAllowMusic();
      if (after.musicAccess === 'denied') snackbar.push('Pyxee may not read your music. You can allow it in the phone\'s Settings, under Apps.');
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  async function addFiles() {
    try {
      await library.backend!.localAddFiles();
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  async function removeFile(path: string) {
    try {
      await library.backend!.localRemoveFile(path);
      snackbar.push('Song taken out of Pyxee. The file stays on your phone.');
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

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

  function playAll(shuffle: boolean) {
    if (tracks.length === 0) return;
    if (shuffle !== player.state.shuffle) player.toggleShuffle();
    player.playTracks(tracks, 0);
  }
</script>

{#if empty && phone}
  <EmptyState
    icon="music"
    title="Play the music on this phone"
    text={info.musicAccess === 'denied'
      ? "Pyxee isn't allowed to read the music on this phone. Allow it in the phone's Settings (Apps, Pyxee, Permissions, Music and audio), or add songs from your files."
      : 'Pyxee lists the songs on your phone with their titles and artists, and keeps the list up to date. Songs elsewhere (an SD card, a USB drive, a cloud drive) can be added from your files.'}
  />
  <div class="flex flex-wrap justify-center gap-2">
    {#if info.musicAccess !== 'denied'}<Button variant="primary" onclick={allowMusic}><Icon name="music" size={18} />Allow access to music</Button>{/if}
    <Button onclick={addFiles}><Icon name="plus" size={18} />Add from files</Button>
  </div>
{:else if empty}
  <EmptyState
    icon="music"
    title="Play the music on this PC"
    text="Choose the folders your music is in. Pyxee reads the titles and artists from your MP3, FLAC, Ogg, Opus, M4A, AAC and WAV files and keeps the list up to date."
  />
  <div class="flex justify-center">
    <Button variant="primary" onclick={addFolder}><Icon name="plus" size={18} />Add a folder</Button>
  </div>
{:else}
  <div class="toolbar">
    {#if phone}
      {#if !allowed && info.musicAccess !== 'denied'}<Button variant="primary" onclick={allowMusic}>Allow access to music</Button>{/if}
      <Button variant={allowed ? 'primary' : 'secondary'} onclick={addFiles}><Icon name="plus" size={18} />Add from files</Button>
    {:else}
      <Button variant="primary" onclick={addFolder}><Icon name="plus" size={18} />Add a folder</Button>
    {/if}
    <Button onclick={rescan} disabled={info.scanning}>Rescan</Button>
    <span class="muted ml-auto" role="status">{status}</span>
  </div>
  {#if phone}
    {#if info.picked.length > 0}
      <details class="my-3">
        <summary class="muted">Added from files ({info.picked.length})</summary>
        <ul class="mt-2 flex flex-col gap-1" aria-label="Songs added from files">
          {#each info.picked as path (path)}
            <li class="flex items-center gap-2">
              <span class="muted min-w-0 flex-1 truncate" title={path}>{decodeURIComponent(path.split('/').pop() ?? path)}</span>
              <Button size="sm" variant="quiet" aria-label="Take {decodeURIComponent(path.split('/').pop() ?? path)} out of Pyxee" onclick={() => removeFile(path)}><Icon name="close" size={16} /></Button>
            </li>
          {/each}
        </ul>
      </details>
    {/if}
  {:else}
  <ul class="my-3 flex flex-col gap-1" aria-label="Music folders">
    {#each info.folders as folder (folder)}
      <li class="flex items-center gap-2">
        <span class="muted min-w-0 flex-1 truncate" title={folder}>{folder}</span>
        {#if info.unreachable.includes(folder)}<span class="accent-text shrink-0">Can't be reached</span>{/if}
        <Button size="sm" variant="quiet" aria-label="Remove {folder}" onclick={() => removeFolder(folder)}><Icon name="close" size={16} /></Button>
      </li>
    {/each}
  </ul>
  {/if}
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
      title={query.trim() ? 'No matches' : info.scanning ? (phone ? 'Reading your music' : 'Reading your folders') : 'No songs found'}
      text={query.trim()
        ? `Nothing on ${thisDevice()} matches that.`
        : info.scanning
          ? 'Songs show up here as soon as they are read.'
          : phone
            ? 'There are no songs on this phone yet.'
            : 'These folders hold no MP3, FLAC, Ogg, Opus, M4A, AAC or WAV files yet.'}
    />
  {:else}
    <div class="toolbar">
      <Button variant="primary" onclick={() => playAll(false)}>Play all</Button>
      <Button onclick={() => playAll(true)}>Shuffle</Button>
    </div>
    <TrackList label="Songs on {thisDevice()}" {tracks} onplay={(i) => player.playTracks(tracks, i)} />
  {/if}
{/if}
