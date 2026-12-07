<script lang="ts">
  import { spotify, isClientId, SPOTIFY_DASHBOARD, SPOTIFY_REDIRECT } from '$lib/spotify.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import Button from './Button.svelte';

  // What was typed wins over the saved id, so a status update never wipes it.
  let typed = $state<string | null>(null);
  const clientId = $derived(typed ?? spotify.status.clientId ?? '');
  const valid = $derived(isClientId(clientId));

  async function connect() {
    if (await spotify.connect(clientId)) {
      typed = null; // show the id as it was saved
      snackbar.push('Spotify connected. Import your playlists from Library > Playlists.');
    }
  }
</script>

<section class="settings-section" aria-label="Spotify">
  <div class="px-3">
    <p class="t-strong">Import playlists from Spotify</p>
    <p class="setting-hint mt-1">
      Reads the names and songs of your own playlists and Liked Songs, and finds each song on YouTube Music. Nothing is
      played from Spotify. It uses your own Spotify app: make one at {SPOTIFY_DASHBOARD} (Web API), add the redirect URI
      <span class="field-mono">{SPOTIFY_REDIRECT}</span>, and paste its client id here. Spotify lets an app in development
      mode read only playlists you own or collaborate on.
    </p>
    <label class="setting-hint mt-2 block">
      Client id
      <input
        class="field field-mono mt-1"
        aria-label="Spotify client id"
        autocomplete="off"
        spellcheck="false"
        maxlength="64"
        placeholder="32 letters and digits"
        value={clientId}
        oninput={(e) => (typed = e.currentTarget.value)}
      />
    </label>
    <p class="setting-hint mt-1" role="status">
      {#if spotify.status.signingIn}
        Waiting for you to allow Pyxee in the browser…
      {:else if spotify.status.connected}
        Connected.{spotify.status.kept ? ' The sign-in is kept in the Windows Credential Manager.' : ' The sign-in is kept until Pyxee quits.'}
      {:else}
        Not connected.
      {/if}
    </p>
    <div class="mt-2 flex gap-2">
      <Button size="sm" variant="primary" disabled={!valid || spotify.busy} onclick={connect}>
        {spotify.status.connected ? 'Sign in again' : 'Connect'}
      </Button>
      {#if spotify.status.connected}
        <Button size="sm" onclick={() => void spotify.disconnect()}>Disconnect</Button>
      {/if}
    </div>
    {#if spotify.error}<p class="accent-text mt-2" role="alert">{spotify.error}</p>{/if}
  </div>
</section>
