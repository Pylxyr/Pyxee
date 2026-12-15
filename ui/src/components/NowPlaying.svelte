<script lang="ts">
  import { wallpaper } from '$lib/wallpaper.svelte';
  import { fly } from 'svelte/transition';
  import { cubicIn, expoOut } from 'svelte/easing';
  import { player, describeFailure } from '$lib/player.svelte';
  import { nav, type NowPlayingTab } from '$lib/nav.svelte';
  import { queueMenu, removeFromQueue } from '$lib/actions';
  import { openTrackMenu } from '$lib/menu';
  import { artistOf, formatTime, titleOf } from '$lib/format';
  import { reorder } from '$lib/reorder';
  import { focusNeighbour } from '$lib/focus';
  import { flipList } from '$lib/flip';
  import { MOTION, markListChange, motionMs, motionPx, swapOnChange, turnOnChange } from '$lib/motion';
  import { sleep } from '$lib/sleep.svelte';
  import { dismissByDrag } from '$lib/sheet';
  import { sleepLabel } from '$lib/lyrics';
  import { look } from '$lib/look.svelte';
  import { heroTones } from '$lib/color';
  import { coverColorsOf } from '$lib/covercolors.svelte';
  import Wash from './Wash.svelte';
  import Button from './Button.svelte';
  import EditableRow from './EditableRow.svelte';
  import { veilOf } from '$lib/revealed.svelte';
  import Icon from './Icon.svelte';
  import IconButton from './IconButton.svelte';
  import LikeButton from './LikeButton.svelte';
  import Backdrop from './Backdrop.svelte';
  import VideoBackdrop from './VideoBackdrop.svelte';
  import LyricsPanel from './LyricsPanel.svelte';
  import PlayButton from './PlayButton.svelte';
  import ArtistAbout from './ArtistAbout.svelte';
  import Seek from './Seek.svelte';
  import Segmented from './Segmented.svelte';
  import Thumb from './Thumb.svelte';
  import VolumeSlider from './VolumeSlider.svelte';


  /** Gives Now Playing the focus when it opens. It takes over the whole window and the page under it goes inert, so the
   *  focus that stayed on the button that opened it would fall to <body>, and a screen reader would say nothing. The
   *  region itself takes it, not a button in it: Space still plays and pauses, and Tab starts at the close button. */
  function takeFocus(node: HTMLElement) {
    node.focus({ preventScroll: true });
  }
  const entry = $derived(player.shown);
  // The page behind the player follows the choice for Home's top card (Settings > Look); Flat surfaces give a plain page.
  // The looks painted in the cover's colors read them only while this page is open (Home has usually read them already).
  const wash = $derived(wallpaper.src || look.value.surfaces === 'flat' ? 'plain' : look.value.hero);
  const washColors = coverColorsOf(() => (nav.nowPlayingOpen && (wash === 'aurora' || wash === 'gradient' || wash === 'vinyl') ? (entry?.track.thumbnail ?? null) : null));
  const washStyle = $derived.by(() => {
    const t = washColors.value ? heroTones(washColors.value) : null;
    return t ? `--hero-a: ${t.a}; --hero-b: ${t.b}; --hero-c: ${t.c}` : undefined;
  });
  // The colored looks are one opaque layer each (Wash): new colors fade a new layer in over the old one, no repaint per frame.
  const painted = $derived(wash === 'aurora' || wash === 'gradient' || wash === 'vinyl');
  let scrub = $state<number | null>(null);
  let focusLyrics = $state(false);
  $effect(() => {
    if (!nav.nowPlayingOpen || nav.tab !== 'lyrics') focusLyrics = false;
  });
  const tabs: { id: NowPlayingTab; label: string }[] = [
    { id: 'upnext', label: 'Up next' },
    { id: 'lyrics', label: 'Lyrics' },
    { id: 'about', label: 'About' },
  ];
  let drag = $state<{ id: number; from: number; to: number } | null>(null);
  let upNextEl = $state<HTMLElement>();
  const upNextRows = () => [...(upNextEl?.querySelectorAll<HTMLElement>('[data-row]') ?? [])];
  const firstRadioId = $derived(player.upNext.find((e) => e.origin === 'radio')?.id ?? null);
  const overOf = (id: number, i: number): 'above' | 'below' | null =>
    drag && drag.to === i && drag.id !== id ? (drag.to < drag.from ? 'above' : 'below') : null;
</script>

{#if nav.nowPlayingOpen && entry}
  <div
    class="np-root fixed inset-0 z-40 flex flex-col overflow-hidden outline-none"
    data-wash={wash}
    data-wallpaper={wallpaper.src ? '' : undefined}
    style:--wallpaper={wallpaper.src ? `url("${wallpaper.src}")` : undefined}
    style:--visibility={wallpaper.visibility / 100}
    data-lyric-focus={focusLyrics && nav.tab === 'lyrics' ? '' : undefined}
    data-testid="np-root"
    data-np-sheet
    use:dismissByDrag
    use:takeFocus
    role="region"
    tabindex="-1"
    aria-label="Now Playing"
    onintroend={() => (nav.npCovering = nav.nowPlayingOpen && !nav.sheetBusy)}
    onoutrostart={() => (nav.npCovering = false)}
    in:fly={{ y: motionPx(96), duration: nav.morphing ? 0 : motionMs(MOTION.slow), easing: expoOut }}
    out:fly={{ y: motionPx(96), duration: nav.morphing ? 0 : motionMs(MOTION.base), easing: cubicIn }}
  >
    {#if wash === 'blur'}<Backdrop class="np-bg" src={entry.track.thumbnail} seed={entry.track.key} />{/if}
    {#if painted}<Wash id="{wash}|{washStyle ?? ''}" look={wash} class="np-wash" style={washStyle} />{/if}
    <!-- After the wash: a video of yours, when chosen, lies over it (under its own veil). -->
    <VideoBackdrop />
    <div class="page-pad flex shrink-0 items-center gap-2 py-3" data-testid="np-header" data-sheet-grab>
      <IconButton icon="down" label="Close Now Playing" size="lg" strong onclick={() => nav.closeNowPlaying()} />
      <span class="t-strong muted">Now playing</span>
      {#if nav.tab === 'lyrics'}
        <Button size="sm" class="lyric-focus" aria-pressed={focusLyrics} onclick={() => (focusLyrics = !focusLyrics)}>
          <Icon name="lyrics" size={16} />Focus lyrics
        </Button>
      {/if}
    </div>

    <div class="np-grid grid min-h-0 w-full flex-1 grid-cols-[minmax(0,1fr)] grid-rows-[auto_minmax(0,1fr)] gap-4 px-6 pb-4 lg:grid-cols-[minmax(0,1fr)_28rem] lg:grid-rows-1 lg:gap-10 lg:pb-8 xl:grid-cols-[minmax(0,1fr)_34rem] 2xl:grid-cols-[minmax(0,1fr)_44rem] 2xl:gap-16 2xl:px-10">
      <!-- Centred with auto margins on the first and last child, not `justify-center`: when the window is too short for
           everything, a centred column overflows at both ends and the top (the cover, the title) is cut off and cannot be
           scrolled to. With auto margins it centres while there is room and starts at the top when there is not. -->
      <section class="flex min-h-0 flex-col items-center gap-3 lg:gap-5 lg:overflow-y-auto [&>:first-child]:mt-auto [&>:last-child]:mb-auto" data-testid="np-controls">
        <div data-sheet-grab role="presentation" oncontextmenu={(ev) => openTrackMenu(entry.track, { event: ev, extras: queueMenu(entry), queue: true })} class="stage-art aspect-square w-[min(56vw,26vh)] shrink-0 lg:w-[min(22rem,48vh)] xl:w-[min(30rem,50vh)] 2xl:w-[min(40rem,56vh)]" data-testid="np-art" data-paused={!player.isPlaying}>
          <Thumb src={entry.track.thumbnail} seed={entry.track.key} size={352} fill rounded="r-lg" />
        </div>
        <div class="np-w flex w-[min(80vw,22rem)] items-center justify-between gap-3 xl:w-[min(80vw,30rem)] 2xl:w-[min(80vw,40rem)]">
          <div class="min-w-0" role="presentation" oncontextmenu={(ev) => openTrackMenu(entry.track, { event: ev, extras: queueMenu(entry), queue: true })}>
            <h1 class="t-title line-clamp-2 break-words" title={titleOf(entry.track)} dir="auto">{titleOf(entry.track)}</h1>
            <p class="np-artist truncate" dir="auto">{artistOf(entry.track)}</p>
          </div>
          <div class="flex items-center">
            <IconButton icon="moon" label="Sleep timer" class="w-auto gap-1 px-2 {sleep.status ? 'text-accent' : ''}" onclick={() => (nav.sleepSheetOpen = true)}>
              {#if sleep.status}<span class="t-caption nums font-semibold" data-testid="sleep-chip">{sleepLabel(sleep.status)}</span>{/if}
            </IconButton>
            <LikeButton track={entry.track} />
          </div>
        </div>
        <div class="np-w w-[min(80vw,22rem)] xl:w-[min(80vw,30rem)] 2xl:w-[min(80vw,40rem)]">
          <Seek positionMs={player.positionMs} durationMs={player.durationMs} onseek={player.seek} accent label="Seek" shape={player.shape} bind:scrub />
          <div class="np-times nums flex justify-between">
            <span>{formatTime(scrub ?? player.positionMs)}</span>
            {#if player.quality}<span class="np-quality" data-testid="stream-quality" title="The audio this stream carries">{player.quality}</span>{/if}
            <span>{player.durationMs ? formatTime(player.durationMs) : 'length unknown'}</span>
          </div>
        </div>
        {#if player.failure}
          <p class="accent-text fail-in" role="alert">
            {describeFailure(player.failure, player.revival)}
            <button class="btn-link ml-2" onclick={player.retry}>{player.revival ? 'Retry now' : 'Retry'}</button>
          </p>
        {/if}
        <div class="np-transport flex items-center gap-4">
          <span class="inline-flex" use:swapOnChange={player.state.shuffle}>
            <IconButton icon="shuffle" label="Shuffle" size="lg" pressed={player.state.shuffle} onclick={player.toggleShuffle} />
          </span>
          <IconButton icon="prev" label="Previous" size="lg" strong iconSize={26} onclick={player.previous} />
          <PlayButton size="lg" announceLoading={false} />
          <IconButton icon="next" label="Next" size="lg" strong iconSize={26} onclick={player.next} />
          <span class="inline-flex" use:turnOnChange={player.state.repeat}>
            <IconButton icon="repeat" label="Repeat: {player.state.repeat}" size="lg" class={player.state.repeat !== 'off' ? 'text-accent' : ''} onclick={player.cycleRepeat}>
              {#if player.state.repeat === 'one'}<span class="absolute right-1 top-1 text-[10px] font-semibold">1</span>{/if}
            </IconButton>
          </span>
        </div>
        <!-- The window's own volume (the deck's slider is under this page), for a keyboard or a finger on a small screen. -->
        <div class="np-volume w-[min(60vw,14rem)] shrink-0" data-testid="np-volume"><VolumeSlider /></div>
      </section>

      <section class="np-panel flex min-h-0 min-w-0 flex-col">
        <div class="grid shrink-0 grid-cols-[minmax(36px,1fr)_auto_minmax(36px,1fr)] items-center" data-testid="np-tabs">
          <Segmented items={tabs} value={nav.tab} onselect={(id) => (nav.tab = id)} label="Now Playing sections" class="col-start-2 min-w-0 flex-nowrap [&_.segment]:whitespace-nowrap [&_.segment]:px-2.5" />
          {#if nav.tab === 'upnext'}
            <IconButton class="justify-self-end" icon="expand" iconSize={17} label="Open queue" title="Open full queue" onclick={() => nav.closeNowPlaying('queue')} />
          {/if}
        </div>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <div class="mt-3 min-h-0 flex-1 overflow-y-auto" role="tabpanel" data-testid="np-scroll" data-scroll tabindex="0">
          {#if nav.tab === 'upnext'}
            <div class="queue-summary">
              <span>Now playing</span>
              <span class="nums">{player.upNext.length} remaining</span>
            </div>
            <ul class="space-y-0.5" bind:this={upNextEl} use:flipList>
              <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
              <li class="row-edit px-2 py-1.5" data-current="true" oncontextmenu={(ev) => openTrackMenu(entry.track, { event: ev, extras: queueMenu(entry), queue: true })}>
                <Thumb src={entry.track.thumbnail} seed={entry.track.key} size={44} rounded="r-sm" />
                <div class="ml-3 min-w-0 flex-1">
                  <div class="trow-title accent-text" dir="auto">{titleOf(entry.track)}</div>
                  <div class="trow-artist">Now playing</div>
                </div>
                <span class="trow-time">{formatTime(entry.track.durationMs)}</span>
              </li>
              {#each player.upNext as e, i (e.id)}
                {#if e.id === firstRadioId}
                  <li class="t-caption muted px-3 pb-1 pt-4">Autoplay · similar songs</li>
                {/if}
                <EditableRow
                  data-row
                  track={e.track}
                  coverSize={44}
                  over={overOf(e.id, i)}
                  dragging={drag?.id === e.id}
                  inQueue
                  menuExtras={() => queueMenu(e)}
                  veiled={veilOf(e.id, true, i + 1)}
                  onplay={() => player.playEntry(e.id)}
                >
                  {#snippet handle()}
                    <span
                      class="handle"
                      role="presentation"
                      title="Drag to reorder"
                      data-testid="upnext-handle"
                      use:reorder={{
                        index: i,
                        rows: upNextRows,
                        onover: (to) => (drag = to === null ? null : { id: e.id, from: i, to }),
                        ondrop: (to) => player.moveUpcoming(e.id, to),
                      }}><Icon name="drag" size={18} /></span>
                  {/snippet}
                  {#snippet actions()}
                    <IconButton icon="top" class="row-top" iconSize={18} label="Play {veilOf(e.id, true, i + 1) ? `song ${i + 1}` : titleOf(e.track)} next" title="Play next" disabled={i === 0} onclick={() => player.moveUpcoming(e.id, 0)} />
                    <IconButton icon="up" iconSize={18} label="Move {veilOf(e.id, true, i + 1) ? `song ${i + 1}` : titleOf(e.track)} up" disabled={i === 0} onclick={() => player.moveUpcoming(e.id, i - 1)} />
                    <IconButton icon="down" iconSize={18} label="Move {veilOf(e.id, true, i + 1) ? `song ${i + 1}` : titleOf(e.track)} down" disabled={i === player.upNext.length - 1} onclick={() => player.moveUpcoming(e.id, i + 1)} />
                    <IconButton icon="close" iconSize={18} label="Remove {veilOf(e.id, true, i + 1) ? `song ${i + 1}` : titleOf(e.track)} from queue" onclick={(ev) => { markListChange(); focusNeighbour(ev.currentTarget); removeFromQueue(e); }} />
                  {/snippet}
                </EditableRow>
              {:else}
                <li class="muted px-3 py-6">Nothing queued after this track.</li>
              {/each}
            </ul>
          {:else if nav.tab === 'lyrics'}
            <LyricsPanel active={nav.tab === 'lyrics'} focused={focusLyrics} />
          {:else}
            <div class="px-3 py-2"><ArtistAbout track={entry.track} large /></div>
          {/if}
        </div>
      </section>
    </div>
  </div>
{/if}
