<script lang="ts">
  import { songs } from '$lib/format';
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { messageOf } from '$lib/backend';
  import { snackbar } from '$lib/snackbar.svelte';
  import { importing } from '$lib/importing.svelte';
  import Button from './Button.svelte';
  import TaskProgress from './TaskProgress.svelte';
  import Sheet from './Sheet.svelte';

  /**
   * Library > Playlists > From a link: the link of a public YouTube, YouTube Music or Deezer playlist becomes a Pyxee
   * playlist, with no account. A Deezer playlist's songs are found on YouTube Music one by one, so its progress shows.
   */
  let { open, onclose, onspotify }: { open: boolean; onclose: () => void; onspotify: () => void } = $props();

  let link = $state('');
  const working = $derived(importing.running);
  const progress = $derived(importing.progress);
  let error = $state<string | null>(null);

  /** A Spotify link is answered with the way that works for Spotify: the listener's own Spotify app. */
  const spotifyLink = $derived(/(^|[/.])(open\.)?spotify\.(com|link)\b/i.test(link.trim()));

  $effect(() => {
    if (!open) {
      error = null;
      if (!working) link = '';
    }
  });

  async function run(e: SubmitEvent) {
    e.preventDefault();
    const backend = library.backend;
    const text = link.trim();
    if (!backend || working || !text) return;
    error = null;
    try {
      const made = await importing.run(() => backend.playlistImportLink(text));
      if (!made) return;
      const left = made.skipped > 0 ? ` ${made.skipped} could not be found on YouTube Music.` : '';
      const stopped = made.stopped ? ` ${made.stopped}` : '';
      importing.announce(made, `Imported “${made.name}” with ${songs(made.songs)}.${left}${stopped}`);
      link = '';
      onclose();
      nav.openPlaylist(made.id);
    } catch (err) {
      error = messageOf(err);
    }
  }
</script>

<Sheet {open} title="Import from a link" {onclose}>
  <form class="px-1" onsubmit={run}>
    <label class="setting-hint block">
      Playlist link
      <input
        class="field mt-1"
        type="text"
        inputmode="url"
        autocomplete="off"
        spellcheck="false"
        maxlength="2000"
        placeholder="https://music.youtube.com/playlist?list=…"
        bind:value={link}
        disabled={working}
        data-testid="link-import-input"
      />
    </label>
    <p class="setting-hint mt-2">A public playlist on YouTube, YouTube Music or Deezer. Copy its link with Share, then paste it here. Deezer's songs are found on YouTube Music.</p>
    {#if working}
      <TaskProgress class="mt-3" label={progress ? 'Finding the songs on YouTube Music' : 'Reading the playlist'} done={progress?.done} total={progress?.total ?? null} />
      {#if progress}<Button size="sm" onclick={() => void importing.cancel()}>Stop matching</Button>{/if}
    {:else if error}
      <p class="accent-text mt-2" role="alert">{error}</p>
    {/if}
    <div class="mt-3 flex justify-end gap-2">
      {#if error && spotifyLink}
        <Button
          type="button"
          onclick={() => {
            onclose();
            onspotify();
          }}>From Spotify</Button
        >
      {/if}
      <Button variant="primary" type="submit" disabled={working || link.trim() === ''}>Import</Button>
    </div>
  </form>
</Sheet>
