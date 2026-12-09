<script lang="ts">
  import { onMount } from 'svelte';
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { messageOf } from '$lib/backend';
  import { snackbar } from '$lib/snackbar.svelte';
  import { spotify } from '$lib/spotify.svelte';
  import type { ImportProgressDto } from '$lib/bindings/ImportProgressDto';
  import type { SpotifyPlaylistDto } from '$lib/bindings/SpotifyPlaylistDto';
  import Button from './Button.svelte';
  import TaskProgress from './TaskProgress.svelte';
  import Sheet from './Sheet.svelte';
  import Skeleton from './Skeleton.svelte';
  import Thumb from './Thumb.svelte';

  /** Lists the listener's Spotify playlists; picking one makes a Pyxee playlist of it (each song found on YouTube Music). */
  let { open, onclose }: { open: boolean; onclose: () => void } = $props();

  let working = $state<string | null>(null);
  let progress = $state<ImportProgressDto | null>(null);

  $effect(() => {
    if (open && spotify.status.connected) void spotify.loadPlaylists();
  });

  onMount(() => {
    let off = () => {};
    let gone = false;
    void library.backend?.onImportProgress((p) => {
      if (working) progress = p;
    }).then((f) => {
      if (gone) f();
      else off = f;
    });
    return () => {
      gone = true;
      off();
    };
  });

  const songs = (n: number) => `${n} ${n === 1 ? 'song' : 'songs'}`;

  async function pick(p: SpotifyPlaylistDto) {
    const backend = library.backend;
    if (!backend || working) return;
    working = p.id;
    progress = null;
    try {
      const made = await backend.spotifyImport(p.id, p.name);
      const left = made.skipped > 0 ? ` ${made.skipped} could not be found on YouTube Music.` : '';
      const stopped = made.stopped ? ` It stopped early: ${made.stopped}` : '';
      snackbar.push(`Imported “${made.name}” with ${songs(made.songs)}.${left}${stopped}`);
      onclose();
      nav.openPlaylist(made.id);
    } catch (e) {
      snackbar.push(messageOf(e));
    } finally {
      working = null;
      progress = null;
    }
  }

  function openSettings() {
    onclose();
    nav.openSettings('connections');
  }
</script>

<Sheet {open} title="Import from Spotify" {onclose}>
  <div class="px-1">
    {#if !spotify.status.connected}
      <p class="muted">Connect your own Spotify app first, in Settings > Connections.</p>
      <div class="mt-3 flex justify-end"><Button variant="primary" onclick={openSettings}>Open Settings</Button></div>
    {:else if spotify.playlistsStatus === 'loading' || spotify.playlistsStatus === 'idle'}
      <Skeleton rows={5} />
    {:else if spotify.playlistsStatus === 'error'}
      <p class="accent-text" role="alert">{spotify.playlistsError}</p>
      <div class="mt-3 flex justify-end"><Button onclick={() => void spotify.loadPlaylists()}>Try again</Button></div>
    {:else if spotify.playlists.length === 0}
      <p class="muted">Your Spotify account has no playlists Pyxee can read.</p>
    {:else}
      {#if working}
        <TaskProgress class="mb-3" label={progress ? 'Finding the songs on YouTube Music' : 'Reading the songs from Spotify'} done={progress?.done} total={progress?.total ?? null} />
      {:else}
        <p class="setting-hint mb-2">Pick one to make a Pyxee playlist of it.</p>
      {/if}
      <ul class="sp-list" aria-label="Your Spotify playlists" aria-busy={working !== null}>
        {#each spotify.playlists as p (p.id)}
          {@const shared = p.total !== null}
          <li class="trow">
            <button
              class="trow-main"
              disabled={!shared || p.total === 0 || working !== null}
              aria-busy={working === p.id}
              title={shared ? undefined : 'Spotify only shares the songs of playlists you own or collaborate on.'}
              onclick={() => void pick(p)}
            >
              <span class="trow-idx" aria-hidden="true"></span>
              <Thumb src={p.image} seed={`spotify:${p.id}`} size={40} rounded="r-sm" />
              <span class="trow-text">
                <span class="trow-title" dir="auto">{p.name}</span>
                <span class="trow-artist" dir="auto">{shared ? `${songs(p.total ?? 0)} · ${p.owner}` : `${p.owner} · songs not shared by Spotify`}</span>
              </span>
              <span></span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</Sheet>

<style>
  .sp-list {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: min(60vh, 520px);
    overflow-y: auto;
  }
  .sp-list .trow-main:disabled {
    cursor: default;
  }
  .sp-list .trow-main:disabled .trow-text {
    opacity: 0.6;
  }
</style>
