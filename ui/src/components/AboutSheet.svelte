<script lang="ts">
  import { nav } from '$lib/nav.svelte';
  import { isPhone, thisDevice } from '$lib/platform.svelte';
  import Button from './Button.svelte';
  import Logo from './Logo.svelte';
  import Sheet from './Sheet.svelte';

  // What Pyxee is, its version, and what it keeps to itself.
  const version = __APP_VERSION__;
</script>

<Sheet open={nav.aboutOpen} title="About Pyxee" onclose={() => (nav.aboutOpen = false)}>
  <div class="about-sheet">
    <div class="about-id">
      <span class="about-logo"><Logo size={44} /></span>
      <div>
        <p class="about-name">Pyxee</p>
        <p class="muted nums" data-testid="about-version">Version {version}</p>
      </div>
    </div>
    <p>
      {isPhone() ? 'A music player for Android: songs from YouTube Music and from this phone' : 'A music player for Windows: songs from YouTube Music and from the folders on this PC'}, with lyrics, a
      queue you can shape and a look that takes its colours from what plays.
    </p>
    <h3 class="about-head">Your listening stays here</h3>
    <ul class="about-list">
      <li>No telemetry: no analytics, no usage reports, no account. Nothing about how you use Pyxee is collected.</li>
      <li>Your history, likes, playlists and settings are kept on {thisDevice()} only. To find and play a song, Pyxee asks YouTube for it, as any player must; it never signs in.</li>
      <li>Home's featured playlists are worked out on {thisDevice()}, from that history. YouTube Music is only asked for its public genre pages, which say nothing about you.</li>
      <li>{isPhone() ? 'Last.fm and Spotify import are' : 'Last.fm, Discord, Spotify import and update checks are'} off until you turn them on.</li>
    </ul>
    <p class="muted about-foot">Open source under the MIT licence. Source, credits and the privacy notes: github.com/Pylxyr/Pyxee</p>
    <div class="flex justify-end"><Button variant="primary" onclick={() => (nav.aboutOpen = false)}>Close</Button></div>
  </div>
</Sheet>
