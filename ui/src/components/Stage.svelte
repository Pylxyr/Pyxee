<script lang="ts">
  import Veil from './Veil.svelte';
  import { veilOf } from '$lib/revealed.svelte';
  import { player, describeFailure } from '$lib/player.svelte';
  import { nav } from '$lib/nav.svelte';
  import { openByDrag } from '$lib/sheet';
  import { artistOf, formatTime, titleOf } from '$lib/format';
  import { flipList } from '$lib/flip';
  import { reorder } from '$lib/reorder';
  import { openTrackMenu } from '$lib/menu';
  import { queueMenu } from '$lib/actions';
  import Button from './Button.svelte';
  import IconButton from './IconButton.svelte';
  import LikeButton from './LikeButton.svelte';
  import Logo from './Logo.svelte';
  import MenuItem from './MenuItem.svelte';
  import PlayButton from './PlayButton.svelte';
  import Seek from './Seek.svelte';
  import SeekWake from './SeekWake.svelte';
  import Thumb from './Thumb.svelte';
  import VolumeSlider from './VolumeSlider.svelte';
  import Icon from './Icon.svelte';
  import PlayingMark from './PlayingMark.svelte';
  import LyricsPanel from './LyricsPanel.svelte';
  import { needle } from '$lib/needle';
  import { library } from '$lib/library.svelte';
  import { shellSettings } from '$lib/shell.svelte';
  import { about } from '$lib/about.svelte';
  import { goToArtist } from '$lib/actions';
  import { isLocalKey } from '$lib/keys';

  // The player of a wide window, in two parts that the shell places on its grid: the deck along the bottom (what is
  // playing, the transport, and a seek line that runs the full width of the window), and from 1440 px the queue lane
  // beside the page, so what comes next stays in sight while you browse.
  // `lane`: the lane has its column (a window of 1440 px or more, and the person has not hidden it). In a narrower
  // window the queue button on the deck opens it as a drawer over the page's right edge.
  // `fullscreen`, `onfullscreen`: the window's full-screen state and the switch for it; `onmini`: opens the mini player
  // (only where there is a window of its own to open it in).
  let { lane = false, room = false, fullscreen = false, onfullscreen, onmini }: {
    lane?: boolean;
    room?: boolean;
    fullscreen?: boolean;
    onfullscreen?: () => void;
    onmini?: () => void;
  } = $props();
  const drawer = $derived(!lane && nav.queueDrawer);
  const queueShown = $derived(lane || drawer);
  function toggleQueue() {
    if (room) nav.laneHidden = !nav.laneHidden;
    else nav.queueDrawer = !nav.queueDrawer;
  }
  const entry = $derived(player.shown);

  // The panel's few lines about the artist: asked for while the panel shows a YouTube song (see about.svelte.ts).
  // The panel's tabs: the queue, the song's lyrics, and a few lines about the artist.
  type LaneTab = 'queue' | 'lyrics' | 'about';
  let laneTab = $state<LaneTab>('queue');
  const LANE_TABS: { id: LaneTab; label: string; aria: string }[] = [
    { id: 'queue', label: 'Queue', aria: 'Up next queue' },
    { id: 'lyrics', label: 'Lyrics', aria: 'Song lyrics' },
    { id: 'about', label: 'About', aria: 'About the artist' },
  ];
  function onTabKey(e: KeyboardEvent) {
    const i = LANE_TABS.findIndex((t) => t.id === laneTab);
    const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    laneTab = LANE_TABS[(i + step + LANE_TABS.length) % LANE_TABS.length]!.id;
    queueMicrotask(() => document.getElementById(`lane-tab-${laneTab}`)?.focus());
  }
  // The artist's About is asked for only while that tab shows (see about.svelte.ts).
  $effect(() => {
    const t = queueShown && laneTab === 'about' ? (entry?.track ?? null) : null;
    about.follow(library.backend, t);
  });
  const aboutNow = $derived(entry && about.current?.name === entry.track.artist.trim() ? about.current : null);
  function openArtist() {
    if (!entry) return;
    nav.queueDrawer = false;
    if (aboutNow?.id) nav.openArtist(aboutNow.name, aboutNow.id);
    else goToArtist(entry.track.artist);
  }

  // The output devices, for the switch on the deck: asked for when the deck appears and again when the list is opened
  // (a device plugged in meanwhile is there).
  $effect(() => {
    if (entry) void shellSettings.loadDevices();
  });
  const devices = $derived(shellSettings.devices);
  const deviceMissing = $derived(!!devices?.selected && !devices.devices.some((d) => d.id === devices.selected));
  const deviceName = $derived(
    !devices ? '' : (devices.devices.find((d) => d.id === devices.selected) ?? devices.devices.find((d) => d.isDefault))?.name ?? 'System default',
  );
  // Where the seek bar's thumb is held (dragged, or released and waiting for the player): the time shows it too.
  let scrub = $state<number | null>(null);

  // Up next can be rearranged by dragging a row itself, with no handle: a click still plays it, a drag moves it.
  let drag = $state<{ id: number; from: number; to: number } | null>(null);
  let laneEl = $state<HTMLElement>();
  const laneRows = () => [...(laneEl?.querySelectorAll<HTMLElement>('[data-lane-row]') ?? [])];
  const overOf = (id: number, i: number): 'above' | 'below' | null =>
    drag && drag.to === i && drag.id !== id ? (drag.to < drag.from ? 'above' : 'below') : null;

  // Escape closes the drawer wherever the focus is (opening it from the deck leaves the focus on the deck's button, not in
  // the drawer). A pop-up menu or a sheet on top of it takes the key first and closes itself.
  function closeDrawerOnEscape(e: KeyboardEvent) {
    if (!drawer || e.key !== 'Escape' || e.defaultPrevented) return;
    if (document.querySelector('[data-sheet], [data-testid="ctx-menu"]')) return;
    e.preventDefault();
    nav.queueDrawer = false;
  }

  // The bar's empty space opens the queue; the buttons and sliders in it keep their own jobs.
  function openQueue(e: MouseEvent) {
    if ((e.target as HTMLElement).closest('button, input, [role="slider"]')) return;
    nav.go('queue');
  }
</script>

<svelte:window onkeydown={closeDrawerOnEscape} />

{#if entry && queueShown}
  {#if drawer}<button class="lane-scrim" aria-label="Close the queue" tabindex="-1" onclick={() => (nav.queueDrawer = false)}></button>{/if}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <aside class="lane" data-drawer={drawer ? '' : undefined} aria-label="Up next" data-testid="queue-lane" onkeydown={(e) => { if (drawer && e.key === 'Escape') { e.stopPropagation(); nav.queueDrawer = false; } }}>
    <div class="lane-tabs">
      <div class="lane-tablist" role="tablist" aria-label="Beside the page" use:needle={{ key: laneTab, bar: 2 }}>
        {#each LANE_TABS as t (t.id)}
          <button role="tab" class="segment" id="lane-tab-{t.id}" aria-controls="lane-panel" aria-label={t.aria} aria-selected={laneTab === t.id} tabindex={laneTab === t.id ? 0 : -1} onkeydown={onTabKey} onclick={() => (laneTab = t.id)}>{t.label}</button>
        {/each}
      </div>
      <span class="lane-head-tools">
        <Button variant="quiet" size="sm" onclick={() => { nav.queueDrawer = false; nav.go('queue'); }}>Open queue</Button>
        <IconButton icon="close" iconSize={18} label="Hide the queue" onclick={toggleQueue} />
      </span>
    </div>
    <div class="lane-panel" id="lane-panel" role="tabpanel" aria-labelledby="lane-tab-{laneTab}">
      {#key laneTab}
        {#if laneTab === 'queue'}
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <ul class="lane-list face-in" data-scroll tabindex="0" use:flipList bind:this={laneEl} aria-label="Playing and up next">
            <li class="lane-now" oncontextmenu={(ev) => openTrackMenu(entry.track, { event: ev, extras: queueMenu(entry), queue: true })}>
              <MenuItem onclick={() => { nav.queueDrawer = false; nav.openNowPlaying(); }}>
                <span class="lane-num" aria-hidden="true">1</span>
                <Thumb src={entry.track.thumbnail} seed={entry.track.key} size={48} rounded="r-sm" />
                <span class="min-w-0 flex-1">
                  <span class="trow-title block" dir="auto">{titleOf(entry.track)}</span>
                  <span class="trow-artist block" dir="auto">{artistOf(entry.track)}</span>
                  <span class="sr-only">{player.isPlaying ? ', now playing' : ', paused'}</span>
                </span>
                <PlayingMark playing={player.isPlaying} />
              </MenuItem>
            </li>
            {#each player.upNext as e, i (e.id)}
              <li
                data-lane-row
                data-over={overOf(e.id, i)}
                data-dragging={drag?.id === e.id ? 'true' : undefined}
                use:reorder={{
                  index: i,
                  rows: laneRows,
                  threshold: 5,
                  onover: (to) => (drag = to === null ? null : { id: e.id, from: i, to }),
                  ondrop: (to) => player.moveUpcoming(e.id, to),
                }}
                oncontextmenu={(ev) => !veilOf(e.id, true, i + 1) && openTrackMenu(e.track, { event: ev, opener: (ev.currentTarget as HTMLElement).querySelector('button'), extras: queueMenu(e), queue: true })}>
                {#if veilOf(e.id, true, i + 1)}
                  {@const veil = veilOf(e.id, true, i + 1)!}
                  <Veil seed={veil.seed} hint="Still to come" detail={veil.detail} onreveal={veil.onreveal} />
                {:else}
                <MenuItem onclick={() => player.playEntry(e.id)}>
                  <span class="lane-num nums" aria-hidden="true">{i + 2}</span>
                  <Thumb src={e.track.thumbnail} seed={e.track.key} size={48} rounded="r-sm" />
                  <span class="min-w-0 flex-1">
                    <span class="trow-title block" dir="auto">{titleOf(e.track)}</span>
                    <span class="trow-artist block" dir="auto">{artistOf(e.track)}</span>
                  </span>
                  <span class="trow-time">{formatTime(e.track.durationMs)}</span>
                </MenuItem>
                {/if}
              </li>
            {:else}
              <li class="t-caption muted px-3 py-3">Nothing queued after this song.</li>
            {/each}
          </ul>
        {:else if laneTab === 'lyrics'}
          <div class="lane-lyrics face-in"><LyricsPanel active /></div>
        {:else}
          <div class="lane-about face-in" data-scroll>
            <p class="lane-about-name" dir="auto">{artistOf(entry.track)}</p>
            {#if isLocalKey(entry.track.key)}
              <p class="lane-about-text">A song from this PC: there is nothing to look up about it.</p>
            {:else if aboutNow?.about}
              <p class="lane-about-text" dir="auto">{aboutNow.about}</p>
              <button class="btn-link" onclick={openArtist}>Go to {aboutNow.name}</button>
            {:else if aboutNow}
              <p class="lane-about-text">YouTube Music has nothing written about this artist.</p>
              <button class="btn-link" onclick={openArtist}>Go to the artist</button>
            {:else}
              <p class="lane-about-text muted">Looking up the artist…</p>
            {/if}
          </div>
        {/if}
      {/key}
    </div>
  </aside>
{:else if lane}
  <!-- Nothing is playing: the column stays, so the page does not jump sideways when the first song starts. -->
  <aside class="lane" aria-label="Queue" data-testid="queue-lane-idle">
    <div class="lane-head">
      <h2 class="t-lead">Up next</h2>
      <IconButton icon="close" iconSize={18} label="Hide the queue" onclick={toggleQueue} />
    </div>
    <div class="lane-idle">
      <div class="lane-idle-disc"><Logo size={44} /></div>
      <p class="t-strong">Nothing queued yet</p>
      <p class="t-caption">Pick a song and what plays next shows up here. Press <kbd>/</kbd> to search.</p>
    </div>
  </aside>
{/if}

{#if entry}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
  <section class="deck" aria-label="Player" data-testid="player-bar" onclick={openQueue} use:openByDrag>
    <!-- What plays: the cover (it grows into Now Playing), the song over its artist, the heart, and the lyrics and queue. -->
    <div class="deck-left">
      {#key entry.track.key}
      <div class="deck-now track-in" role="presentation" oncontextmenu={(ev) => openTrackMenu(entry.track, { event: ev, opener: ev.currentTarget.querySelector('button'), extras: queueMenu(entry), queue: true })}>
        <button class="deck-art" data-np-source data-paused={!player.isPlaying} aria-label="Open Now Playing" onclick={() => nav.openNowPlaying()}>
          <Thumb src={entry.track.thumbnail} seed={entry.track.key} size={72} fill rounded="r-sm" />
        </button>
        {#if player.failure}
          <p class="t-caption accent-text fail-in deck-fail" role="alert">
            <span class="min-w-0 flex-1 truncate">{describeFailure(player.failure, player.revival)}</span>
            <Button variant="primary" size="sm" onclick={player.retry}>{player.revival ? 'Retry now' : 'Retry'}</Button>
          </p>
        {:else}
          <p class="deck-song" title="{titleOf(entry.track)} – {artistOf(entry.track)}">
            <span class="deck-title" dir="auto">{titleOf(entry.track)}</span>
            <span class="deck-artist" dir="auto">{artistOf(entry.track)}</span>
          </p>
        {/if}
      </div>
      {/key}
      <span class="deck-tools">
        <LikeButton track={entry.track} />
        <IconButton icon="plus" label="Add this song to a playlist" iconSize={18} onclick={() => (nav.pickTrack = entry.track)} />
        <IconButton icon="lyrics" label="Lyrics" iconSize={18} onclick={() => { nav.tab = 'lyrics'; nav.openNowPlaying(); }} />
        {#if nav.route !== 'queue'}<IconButton icon="queue" label={queueShown ? 'Hide the queue' : 'Show the queue'} iconSize={18} pressed={queueShown} onclick={toggleQueue} />{/if}
      </span>
    </div>
    <!-- The transport, with the big round play button in the middle, over the seek line between its two times. -->
    <div class="deck-center">
      <div class="deck-transport">
        <IconButton icon="shuffle" label="Shuffle" iconSize={18} pressed={player.state.shuffle} onclick={player.toggleShuffle} />
        <IconButton icon="prev" label="Previous" strong iconSize={20} onclick={player.previous} />
        <PlayButton />
        <IconButton icon="next" label="Next" strong iconSize={20} onclick={player.next} />
        <IconButton icon="repeat" label="Repeat: {player.state.repeat}" iconSize={18} class={player.state.repeat !== 'off' ? 'text-accent' : ''} onclick={player.cycleRepeat}>
          {#if player.state.repeat === 'one'}<span class="absolute right-1 top-1 text-[10px] font-semibold">1</span>{/if}
        </IconButton>
      </div>
      <div class="deck-seekrow">
        <span class="deck-time nums">{formatTime(scrub ?? player.positionMs)}</span>
        <div class="deck-seek">
          <Seek positionMs={player.positionMs} durationMs={player.durationMs} onseek={player.seek} accent label="Seek" bind:scrub />
          <SeekWake songKey={entry.track.key} />
        </div>
        <span class="deck-time nums">{player.durationMs ? formatTime(player.durationMs) : '--:--'}</span>
      </div>
    </div>
    <!-- Where it plays and how loud, and the bigger and smaller ways to see it. -->
    <div class="deck-extra">
      {#if devices && devices.devices.length > 0}
        <label class="deck-device" title="Output device: {deviceName}">
          <Icon name="speaker" size={16} />
          <span class="deck-device-name">{deviceName}</span>
          <select
            aria-label="Output device"
            value={devices.selected ?? ''}
            onpointerdown={() => void shellSettings.loadDevices()}
            onchange={(e) => void shellSettings.chooseDevice(e.currentTarget.value || null)}
          >
            <option value="">Follow the system default</option>
            {#each devices.devices as d (d.id)}<option value={d.id}>{d.name}{d.isDefault ? ' (system default)' : ''}</option>{/each}
            {#if deviceMissing}<option value={devices.selected ?? ''} disabled>The chosen device (not connected)</option>{/if}
          </select>
        </label>
      {/if}
      <div class="deck-volume"><VolumeSlider /></div>
      {#if onfullscreen}<IconButton icon="fullscreen" iconSize={18} label={fullscreen ? 'Leave full screen' : 'Full screen'} pressed={fullscreen} onclick={onfullscreen} />{/if}
      {#if onmini}<IconButton icon="mini" iconSize={18} label="Mini player" onclick={onmini} />{/if}
      <IconButton icon="expand" iconSize={18} label="Expand Now Playing" onclick={() => nav.openNowPlaying()} />
    </div>
  </section>
{:else}
  <section class="deck deck-empty" aria-label="Player">
    <Logo size={24} />
    <p class="muted">Nothing playing. Pick a song and it shows up here.</p>
  </section>
{/if}
