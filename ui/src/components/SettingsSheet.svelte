<script lang="ts">
  import Select from './Select.svelte';
  import { messageOf, type Backend } from '$lib/backend';
  import type { LogInfoDto } from '$lib/bindings/LogInfoDto';
  import { nav, type SettingsTab } from '$lib/nav.svelte';
  import { theme, type DynamicMode } from '$lib/theme.svelte';
  import { sleep } from '$lib/sleep.svelte';
  import { sleepLabel } from '$lib/lyrics';
  import { shellSettings } from '$lib/shell.svelte';
  import { CROSSFADE_SECONDS, prefs, LEVEL_TARGETS } from '$lib/prefs.svelte';
  import { UI_SCALES, type UiScale } from '$lib/uiscale';
  import { hasOwnWindow } from '$lib/windowControls';
  import { isPhone, platform, thisDevice } from '$lib/platform.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { needle } from '$lib/needle';
  import { MOTION, motionMs, motionPx } from '$lib/motion';
  import { settingMatches } from '$lib/settingsfind';
  import { fly } from 'svelte/transition';
  import { expoOut } from 'svelte/easing';
  import Button from './Button.svelte';
  import Icon from './Icon.svelte';
  import IconButton from './IconButton.svelte';
  import EqSection from './EqSection.svelte';
  import TuneSection from './TuneSection.svelte';
  import SponsorBlockSection from './SponsorBlockSection.svelte';
  import LibraryBackupSection from './LibraryBackupSection.svelte';
  import SpotifySection from './SpotifySection.svelte';
  import OutputDevice from './OutputDevice.svelte';
  import LookSection from './LookSection.svelte';
  import VideoBackdropSection from './VideoBackdropSection.svelte';
  import Segmented from './Segmented.svelte';
  import Sheet from './Sheet.svelte';
  import ThemePicker from './ThemePicker.svelte';
  import Toggle from './Toggle.svelte';
  import UpdatesSection from './UpdatesSection.svelte';

  const DYNAMIC_MODES: { id: DynamicMode; label: string; hint: string }[] = [
    { id: 'single', label: 'Single colour', hint: "The cover's main colour tints everything, and the second colour is turned around the colour wheel from it." },
    {
      id: 'several',
      label: 'Several colours',
      hint: "The cover's own colours are spread over the player: its main colour for buttons and the chosen song, the next for progress bars and switches, the rest for small highlights. A grey cover stays grey. Flat surfaces keep one colour.",
    },
  ];

  let { backend }: { backend: Backend | null } = $props();
  let logInfo = $state<LogInfoDto | null>(null);

  // The log location is looked up when the sheet opens. Logging is off by default: the Diagnostics section is only there when it is on.
  $effect(() => {
    if (nav.themeSheetOpen && backend) void backend.logInfo().then((i) => (logInfo = i));
  });

  // Settings is a panel with a list of categories on its side (above it in a narrow window); one category shows at a time.
  // On a phone there is no tray, start-up, toast, Discord, output device or self-updater (the system and the APK from
  // GitHub take care of those), so their settings are not shown at all.
  const phone = $derived(isPhone());
  const TABS = $derived<{ id: SettingsTab; label: string; icon: string; blurb: string }[]>([
    { id: 'appearance', label: 'Appearance', icon: 'palette', blurb: 'Theme, colors and size' },
    { id: 'layout', label: 'Layout', icon: 'layout', blurb: 'Corners, surfaces, panels and the home page' },
    {
      id: 'playback',
      label: 'Playback',
      icon: 'music',
      blurb: phone ? 'Crossfade, volume, equalizer and SponsorBlock' : 'Output device, crossfade, volume, equalizer and SponsorBlock',
    },
    phone
      ? { id: 'system', label: 'Phone', icon: 'phone', blurb: 'Mobile data and sleep timer' }
      : { id: 'system', label: platform.os === 'windows' ? 'Windows' : 'System', icon: 'monitor', blurb: 'Tray, notifications and sleep timer' },
    { id: 'connections', label: 'Connections', icon: 'plug', blurb: phone ? 'Last.fm and Spotify import' : 'Discord, Last.fm and Spotify import' },
    { id: 'library', label: 'Library', icon: 'library', blurb: 'Back up and restore' },
    { id: 'updates', label: 'Updates', icon: 'refresh', blurb: 'Pyxee and its tools' },
    { id: 'diagnostics', label: 'Diagnostics', icon: 'bug', blurb: 'The log file' },
  ]);
  const tabs = $derived(
    TABS.filter((t) => (t.id === 'updates' ? backend !== null && !phone : t.id === 'diagnostics' ? logInfo?.enabled === true : true)),
  );
  const tab = $derived(tabs.find((t) => t.id === nav.settingsTab) ?? tabs[0]!);

  // "Find a setting": the categories narrow to those holding a setting with those words; Enter opens the first.
  let find = $state('');
  const shown = $derived(find.trim() ? tabs.filter((t) => settingMatches(t.id, t.label, t.blurb, find, phone)) : tabs);
  function findKeys(e: KeyboardEvent) {
    if (e.key === 'Enter' && shown[0]) nav.settingsTab = shown[0].id;
    else if (e.key === 'Escape' && find) {
      e.stopPropagation();
      find = '';
    }
  }

  // The pane arrives from the side of the category chosen: from below when it is further down the list, from above
  // when it is higher (a one-shot transition; none under reduced motion).
  let dir = $state(1);
  let lastIndex = -1;
  $effect.pre(() => {
    const at = TABS.findIndex((t) => t.id === tab.id);
    dir = at >= lastIndex ? 1 : -1;
    lastIndex = at;
  });

  /** Arrow keys walk the categories, as they do in a tab list. */
  function navKeys(e: KeyboardEvent) {
    const horizontal = matchMedia('(max-width: 719px)').matches;
    const next = e.key === (horizontal ? 'ArrowRight' : 'ArrowDown') ? 1 : e.key === (horizontal ? 'ArrowLeft' : 'ArrowUp') ? -1 : 0;
    if (next === 0) return;
    e.preventDefault();
    const list = shown.length > 0 ? shown : tabs;
    const at = list.findIndex((t) => t.id === tab.id);
    const to = list[(at + next + list.length) % list.length]!;
    nav.settingsTab = to.id;
    void Promise.resolve().then(() => document.getElementById(`settings-tab-${to.id}`)?.focus());
  }

  async function copyLogPath() {
    try {
      await navigator.clipboard.writeText(logInfo?.file ?? '');
      snackbar.push('Log file path copied');
    } catch {
      snackbar.push('Could not copy. Select the path and copy it by hand.');
    }
  }
</script>

<Sheet open={nav.themeSheetOpen} title="Settings" side="dialog" onclose={() => (nav.themeSheetOpen = false)}>
  <div class="settings">
    <nav class="settings-nav" aria-label="Settings categories">
      <h2 class="settings-nav-title">Settings</h2>
      <input class="field settings-find" type="search" placeholder="Find a setting" aria-label="Find a setting" bind:value={find} onkeydown={findKeys} />
      <div class="settings-tabs" role="tablist" aria-orientation="vertical" tabindex="-1" onkeydown={navKeys} use:needle={{ key: `${tab.id}|${shown.map((t) => t.id).join()}` }}>
        {#each shown as t (t.id)}
          <button
            id="settings-tab-{t.id}"
            class="settings-tab"
            role="tab"
            aria-selected={t.id === tab.id}
            aria-controls="settings-pane"
            tabindex={t.id === tab.id ? 0 : -1}
            onclick={() => (nav.settingsTab = t.id)}
          ><Icon name={t.icon} size={18} /><span>{t.label}</span></button>
        {/each}
      </div>
      {#if shown.length === 0}<p class="muted settings-none" role="status">No setting matches “{find.trim()}”.</p>{/if}
    </nav>

    <div class="settings-main">
      <header class="settings-head">
        <div class="min-w-0">
          <h2 class="t-title" data-testid="settings-heading">{tab.label}</h2>
          <p class="muted settings-blurb">{tab.blurb}</p>
        </div>
        <IconButton icon="close" label="Close Settings" onclick={() => (nav.themeSheetOpen = false)} />
      </header>

      <div id="settings-pane" class="settings-pane" role="tabpanel" aria-labelledby="settings-tab-{tab.id}" data-scroll>
        {#key tab.id}
        <div in:fly={{ y: motionPx(dir * 16), duration: motionMs(MOTION.slow), easing: expoOut }}>
        {#if tab.id === 'appearance'}
          <section class="settings-section" aria-label="Appearance">
            <ThemePicker />
            <Toggle
              label="Color from album art"
              hint="The cover of the song that is playing colours the whole theme: background, panels, text and accent. The theme you pick above still decides whether that is light or dark."
              checked={theme.settings.dynamicColor}
              onchange={(on) => theme.update({ dynamicColor: on })}
            />
            {#if theme.settings.dynamicColor}
              <div class="look-group">
                <p class="look-label">Colours from the cover</p>
                <Segmented
                  mode="toggle"
                  label="Colours from the cover"
                  items={DYNAMIC_MODES.map((m) => ({ id: m.id, label: m.label }))}
                  value={theme.settings.dynamicMode}
                  onselect={(id) => theme.update({ dynamicMode: id })}
                />
                <p class="setting-hint">{DYNAMIC_MODES.find((m) => m.id === theme.settings.dynamicMode)?.hint}</p>
              </div>
            {/if}
            {#if hasOwnWindow()}
              <div class="setting-hint mt-3 block px-3">
                Interface size
                <Select
                  class="mt-1"
                  label="Interface size"
                  value={prefs.uiScale}
                  options={UI_SCALES.map((s) => ({ value: s.id, label: s.label }))}
                  onchange={(v) => prefs.setUiScale(v as UiScale)}
                />
                <span class="mt-1 block">Automatic enlarges a very large, unscaled screen (such as a 4K monitor at 100%) and leaves the rest alone.</span>
              </div>
            {/if}
          </section>
        {:else if tab.id === 'layout'}
          <LookSection />
          <VideoBackdropSection {backend} />
        {:else if tab.id === 'playback'}
          <section class="settings-section" aria-label="Playback">
            <div class="setting-hint block px-3">
              Crossfade between songs
              <Select
                class="mt-1"
                label="Crossfade between songs"
                value={String(prefs.crossfade)}
                options={CROSSFADE_SECONDS.map((s) => ({ value: String(s), label: s === 0 ? 'Off' : `${s} seconds` }))}
                onchange={(v) => prefs.setCrossfade(Number(v))}
              />
              <span class="mt-1 block">One song fades out while the next fades in. It only happens when a song ends by itself: Next, Previous, seeking and stopping stay instant. A song whose length is unknown plays without it. Off keeps songs joined without a gap.</span>
            </div>
            <Toggle
              label="Automix"
              hint="Chooses for each pair of songs how one goes into the next, from what Pyxee measured of both: songs that run into each other (an album that plays on) stay joined without a gap; songs with a steady beat within 8% of each other are mixed on the beat, the end of the first one gently changing speed (never pitch) to meet the next; others overlap for 3 to 12 seconds where the first one fades. In a mix the bass of the two songs is handed over in the middle instead of doubling up. Songs not measured yet use the crossfade above."
              checked={prefs.automix}
              onchange={(on) => prefs.setAutomix(on)}
            />
            <Toggle
              label="Even out the volume"
              hint={`Brings songs to a common loudness, so the next one is not suddenly louder or quieter. Pyxee measures each song as it loads (EBU R128) and remembers the result. Until then it goes by what YouTube states, or the ReplayGain tag of a file on ${thisDevice()}. A quiet song is turned up only as far as its peaks leave room, so nothing clips.`}
              checked={prefs.leveling}
              onchange={(on) => prefs.setLeveling(on)}
            />
            {#if prefs.leveling}
              <div class="setting-hint block px-3">
                Loudness target
                <Select
                  class="mt-1"
                  label="Loudness target"
                  value={String(prefs.levelTarget)}
                  options={LEVEL_TARGETS.map((t) => ({ value: String(t.lufs), label: t.label }))}
                  onchange={(v) => prefs.setLevelTarget(Number(v))}
                />
                <span class="mt-1 block">Normal matches what most streaming services play at. Quieter targets keep more of the difference between a song's soft and loud parts.</span>
              </div>
            {/if}
            {#if !phone}<OutputDevice />{/if}
          </section>
          <EqSection />
          <TuneSection />
          <SponsorBlockSection />
        {:else if tab.id === 'system'}
          <section class="settings-section" aria-label={tab.label}>
            {#if !phone}
            <Toggle
              label="Keep playing in the tray when the window is closed"
              hint={platform.os === 'linux' ? 'Needs a tray on your desktop: KDE Plasma has one, GNOME needs the "AppIndicator and KStatusNotifierItem Support" extension. Without a tray, closing the window leaves no way back to it except starting Pyxee again.' : undefined}
              checked={shellSettings.settings.closeToTray} onchange={(on) => shellSettings.update({ closeToTray: on })} />
            <Toggle
              label="Keep the window on top of other windows"
              hint={platform.os === 'linux' ? 'Some desktops (most on Wayland) decide this themselves and may not keep it on top. It is also in the tray menu.' : 'It is also in the tray menu, by the mini player.'}
              checked={shellSettings.settings.alwaysOnTop} onchange={(on) => shellSettings.update({ alwaysOnTop: on })} />
            <Toggle label={platform.os === 'windows' ? 'Start Pyxee when I sign in to Windows' : 'Start Pyxee when I sign in'} checked={shellSettings.settings.startWithWindows} onchange={(on) => shellSettings.update({ startWithWindows: on })} />
            <Toggle label="Show a notification when the song changes" checked={shellSettings.settings.toastOnChange} onchange={(on) => shellSettings.update({ toastOnChange: on })} />
            {#if platform.os === 'windows'}
              <Toggle
                label="Show previous, play and next buttons in the notification area"
                hint="They sit beside the Pyxee icon, and the song title shows when you point at it. Windows may put new icons in the hidden-icons flyout (the ^ arrow): drag them out onto the taskbar once and Windows remembers."
                checked={shellSettings.settings.trayControls}
                onchange={(on) => shellSettings.update({ trayControls: on })}
              />
              <Toggle label="Clicking the Pyxee tray icon opens the mini controls (otherwise it opens the window)" checked={shellSettings.settings.flyoutOnClick} onchange={(on) => shellSettings.update({ flyoutOnClick: on })} />
            {/if}
            {/if}
            {#if phone}
              <Toggle
                label="Fetch ahead on mobile data"
                hint="Downloads the next song before it starts, measures songs for automix and even volume, and plays music videos behind Now Playing, also on mobile data or a hotspot. Off, these wait for Wi-Fi: the next song then loads when it starts. The song you are listening to always plays."
                checked={prefs.fetchAheadOnMetered}
                onchange={(on) => prefs.setFetchAheadOnMetered(on)}
              />
            {/if}
            {#if shellSettings.error}<p class="accent-text px-3" role="alert">Could not save that setting ({shellSettings.error}).</p>{/if}
            <button class="menu-item justify-between" onclick={() => { nav.themeSheetOpen = false; nav.sleepSheetOpen = true; }}>
              <span>Sleep timer</span><span class="muted">{sleepLabel(sleep.status)}</span>
            </button>
          </section>
        {:else if tab.id === 'connections'}
          <section class="settings-section" aria-label="Connections">
            {#if !phone}
              <Toggle
                label="Show what I'm playing on Discord"
                hint={'Shows "Listening to Pyxee" with the current song in the Discord desktop app, while it is running.'}
                checked={shellSettings.settings.discordPresence}
                onchange={(on) => shellSettings.update({ discordPresence: on })}
              />
            {/if}
            <Toggle
              label="Scrobble what I play to Last.fm"
              hint="Sends the songs you listen to, and the one playing now, to your Last.fm account. The first time, your browser opens so you can allow Pyxee."
              checked={shellSettings.settings.lastfmScrobbling}
              onchange={(on) => shellSettings.update({ lastfmScrobbling: on })}
            />
            <div class="px-3">
              <p class="muted t-caption">Signs out of Last.fm and deletes the sign-in Pyxee saved and any scrobbles still waiting to be sent. Scrobbling is switched off; turn it on to sign in again. What Last.fm already has stays on your Last.fm account.</p>
              <div class="mt-2">
                <Button size="sm" onclick={async () => { if (await shellSettings.clearLastfm()) snackbar.push('Last.fm data cleared'); }}>Clear Last.fm data</Button>
              </div>
            </div>
            {#if shellSettings.error}<p class="accent-text px-3" role="alert">Could not save that setting ({shellSettings.error}).</p>{/if}
          </section>
          <SpotifySection />
        {:else if tab.id === 'library'}
          <LibraryBackupSection />
        {:else if tab.id === 'updates'}
          {#if backend}<UpdatesSection {backend} />{/if}
        {:else if tab.id === 'diagnostics' && logInfo?.enabled}
          <section class="settings-section px-3" aria-label="Diagnostics">
            <p class="muted">Pyxee keeps a log of what it does. If a song won't play or keeps skipping, the log says why.</p>
            <p class="well t-caption mt-2 select-all break-all" data-testid="log-path">{logInfo.file}</p>
            {#if logInfo.error}<p class="accent-text mt-1" role="alert">{logInfo.error}</p>{/if}
            <div class="mt-2 flex gap-2">
              {#if !phone}<Button variant="primary" size="sm" onclick={() => backend?.openLogFolder().catch((e) => snackbar.push(messageOf(e)))}>Open log folder</Button>{/if}
              <Button size="sm" onclick={copyLogPath}>Copy path</Button>
            </div>
          </section>
        {/if}
        </div>
        {/key}
      </div>
    </div>
  </div>
</Sheet>
