<script lang="ts">
  import type { Backend } from '$lib/backend';
  import { messageOf } from '$lib/backend';
  import type { UpdateProgressDto } from '$lib/bindings/UpdateProgressDto';
  import type { YtdlpUpdateDto } from '$lib/bindings/YtdlpUpdateDto';
  import { updates } from '$lib/updates.svelte';
  import { shellSettings } from '$lib/shell.svelte';
  import { prefs } from '$lib/prefs.svelte';
  import { search } from '$lib/search.svelte';
  import { platform } from '$lib/platform.svelte';
  import { onMount } from 'svelte';
  import Button from './Button.svelte';
  import Toggle from './Toggle.svelte';
  import UpdateProgress from './UpdateProgress.svelte';

  let { backend }: { backend: Backend } = $props();

  let helperStatus = $state('');
  let helperBusy = $state(false);
  let pendingHelper = $state<boolean | null>(null);
  async function helper(action: 'install' | boolean) {
    if (helperBusy) return;
    helperBusy = true;
    try {
      if (action === 'install' && backend.installPlaybackHelper) {
        helperStatus = 'Downloading and checking the helper…';
        await backend.installPlaybackHelper();
        helperStatus = 'Installed. Turn on the switch to use it.';
      } else if (typeof action === 'boolean' && backend.setPlaybackHelper) {
        pendingHelper = action;
        prefs.playbackHelper = await backend.setPlaybackHelper(action);
        helperStatus = action && !prefs.playbackHelper ? 'No helper found. Install it first.' : '';
      }
    } catch (e) {
      helperStatus = messageOf(e);
    } finally {
      pendingHelper = null;
      helperBusy = false;
    }
  }

  type Phase = 'idle' | 'checking' | 'installing';

  let toolPhase = $state<Phase>('idle');
  let tool = $state<YtdlpUpdateDto | null>(null);
  /** The check found no yt-dlp when the install began (so the result says "Installed", not "Updated"). */
  let toolWasMissing = $state(false);
  let toolInstalled = $state<string | null>(null);
  let toolError = $state<string | null>(null);

  let toolProgress = $state<UpdateProgressDto | null>(null);

  onMount(() => {
    let off = () => {};
    let gone = false;
    backend
      .onUpdateProgress((p) => {
        if (p.target !== 'app') toolProgress = p; // the app's own download is followed by the update store
      })
      .then((f) => (gone ? f() : (off = f)));
    return () => {
      gone = true;
      off();
    };
  });

  /** Saves the choice, then looks again so the answer on screen matches it. */
  async function setPrereleases(on: boolean) {
    await shellSettings.update({ checkPrereleases: on });
    if (!shellSettings.error && updates.phase === 'idle') updates.check(backend);
  }

  async function checkTool() {
    toolPhase = 'checking';
    toolError = null;
    toolInstalled = null;
    try {
      tool = await backend.updateCheckYtdlp();
    } catch (e) {
      tool = null;
      toolError = messageOf(e);
    }
    toolPhase = 'idle';
  }

  async function installTool() {
    toolWasMissing = !tool?.currentVersion;
    toolPhase = 'installing';
    toolError = null;
    toolProgress = null;
    try {
      toolInstalled = await backend.updateInstallYtdlp();
      tool = await backend.updateCheckYtdlp().catch(() => ({ available: false, currentVersion: toolInstalled }));
      // Search reads which kinds it offers again now that a yt-dlp is there.
      search.init(backend);
    } catch (e) {
      toolError = messageOf(e);
    }
    toolPhase = 'idle';
    toolProgress = null;
  }

</script>

<section class="settings-section px-3" aria-label="Updates">
  <h3 class="group-title !px-0">Updates</h3>

  <div class="well mt-2">
    <p class="t-strong">Pyxee</p>
    <p class="muted mt-1" role="status" data-testid="app-update-status">
      {#if updates.phase === 'checking'}Checking for a newer version…
      {:else if updates.phase === 'installing'}Downloading and checking the installer. Pyxee closes when it starts.
      {:else if updates.info && updates.info.available}Version {updates.info.latest} is available (you have {updates.info.current}).
      {:else if updates.info}You have the latest version ({updates.info.current}).
      {:else if platform.os === 'windows'}Looks at the GitHub releases. The installer's SHA-256 is checked before it runs; it is not code-signed yet, so Windows SmartScreen may ask.
      {:else}Looks at the GitHub releases. Your package manager installs Pyxee updates; this only tells you when a newer version is out.{/if}
    </p>
    {#if updates.phase === 'installing' && updates.progress}
      <UpdateProgress class="mt-3" progress={updates.progress} what={updates.info?.latest ?? 'Pyxee'} testid="app-update-progress" />
    {/if}
    {#if updates.info?.available && updates.info.portable}
      <p class="t-caption muted mt-1 break-all" data-testid="portable-update">This is a portable copy. Download the new zip from {updates.info.notesUrl} and unpack it over this folder; your data folder stays.</p>
    {:else if updates.info?.available && !updates.info.installable}
      <p class="t-caption muted mt-1 break-all">
        {#if platform.os === 'windows'}This release has no installer with a checksum list attached. Download it from {updates.info.notesUrl}{:else}Update Pyxee with your package manager. The release is at {updates.info.notesUrl}{/if}
      </p>
    {/if}
    {#if updates.error}<p class="accent-text mt-1" role="alert">{updates.error}</p>{/if}
    <div class="mt-2 flex flex-wrap gap-2">
      <Button size="sm" disabled={updates.phase !== 'idle'} onclick={() => updates.check(backend)}>Check for updates</Button>
      {#if updates.info?.available}
        <Button size="sm" disabled={updates.phase === 'installing'} onclick={() => updates.openChangelog()}>What's new</Button>
        {#if !updates.info.installable}
          <Button size="sm" onclick={() => backend.openReleasePage().catch((e) => (updates.error = messageOf(e)))}>Open release page</Button>
        {/if}
        {#if updates.info.installable}
          <Button size="sm" variant="primary" disabled={updates.phase !== 'idle'} onclick={() => updates.install(backend)}>Download and install {updates.info.latest}</Button>
        {/if}
      {/if}
    </div>
    <Toggle
      label="Check for updates on startup"
      hint="When Pyxee starts it asks GitHub once whether a newer version is out, and opens what's new if there is one. Off by default: until you turn this on, Pyxee only looks when you press Check for updates."
      checked={prefs.checkUpdatesAtStart}
      onchange={(on) => prefs.setCheckUpdatesAtStart(on)}
    />
    <Toggle
      label="Include pre-releases"
      hint="Also offers release candidates (versions such as 0.6.0-rc1). They are for testing and may have bugs. A copy that already is a pre-release keeps getting them whatever this says."
      checked={shellSettings.settings.checkPrereleases}
      onchange={setPrereleases}
    />
  </div>

  <div class="well mt-2">
    <p class="t-strong">yt-dlp (optional)</p>
    <p class="muted mt-1" role="status" data-testid="ytdlp-update-status">
      {#if toolPhase === 'checking'}Checking…
      {:else if toolPhase === 'installing'}Downloading, checking and testing the new yt-dlp…
      {:else if toolInstalled}{toolWasMissing ? 'Installed' : 'Updated to'} {toolInstalled}. {prefs.ytdlp ? 'It is used from the next search.' : 'It is not used until you turn on Use yt-dlp.'}
      {:else if tool && !tool.currentVersion}yt-dlp is not installed. Pyxee plays and searches music without it. Installing it adds a fallback for when YouTube does not answer directly.
      {:else if tool && tool.available}A newer yt-dlp is available ({tool.currentVersion} is installed).
      {:else if tool}yt-dlp is up to date ({tool.currentVersion}).
      {:else}Pyxee does not include yt-dlp. You can add it here: the download is checked against yt-dlp's published SHA-256 and test-run before it is used; if anything fails, nothing changes.{/if}
    </p>
    {#if toolPhase === 'installing' && toolProgress}
      <UpdateProgress class="mt-3" progress={toolProgress} what="yt-dlp" testid="ytdlp-update-progress" />
    {/if}
    {#if toolError}<p class="accent-text mt-1" role="alert">{toolError}</p>{/if}
    <div class="mt-2">
      <Toggle
        label="Use yt-dlp"
        hint="Off by default: Pyxee never starts a yt-dlp it finds (next to the app, in its data folder or on your PATH, including one from an older Pyxee) until you turn this on. Off, Pyxee asks YouTube directly. On, yt-dlp is the fallback when YouTube does not answer. Applies from the next search or song."
        checked={prefs.ytdlp}
        onchange={(on) => prefs.setYtdlp(on)}
      />
    </div>
    <div class="mt-2 flex flex-wrap gap-2">
      <Button size="sm" disabled={toolPhase !== 'idle'} onclick={checkTool}>Check yt-dlp</Button>
      {#if tool?.available && !toolInstalled}
        <Button size="sm" variant="primary" disabled={toolPhase !== 'idle'} onclick={installTool}>{tool.currentVersion ? 'Update yt-dlp' : 'Install yt-dlp'}</Button>
      {/if}
    </div>
  </div>
  {#if backend.setPlaybackHelper && backend.installPlaybackHelper}
    <div class="mt-5">
      <Toggle
        label="Allow the playback helper for this session"
        hint="If the usual players fail, Pyxee can run rustypipe-botguard. Only the pinned copy that Install playback helper puts in its tools folder is used. It contacts YouTube BotGuard and uses the video and visitor IDs. This resets when Pyxee quits."
        disabled={helperBusy}
        checked={pendingHelper ?? prefs.playbackHelper}
        onchange={(on) => void helper(on)}
      />
      <div class="mt-2 flex flex-wrap gap-2">
        <Button size="sm" disabled={helperBusy || prefs.playbackHelper} onclick={() => helper('install')}>Install playback helper</Button>
      </div>
      <p class="t-caption muted mt-1" role="status">{helperStatus || 'Optional download from Codeberg, version 0.1.2. Installing leaves the switch off.'}</p>
    </div>
  {/if}
</section>
