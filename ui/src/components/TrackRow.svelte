<script lang="ts">
  import { isPhone } from '$lib/platform.svelte';
  import { highlight } from '$lib/highlight';
  import { availability } from '$lib/availability.svelte';
  import { library } from '$lib/library.svelte';
  import { openTrackMenu } from '$lib/menu';
  import { player } from '$lib/player.svelte';
  import { artistOf, formatTime, titleOf } from '$lib/format';
  import { popOnChange, reveal } from '$lib/motion';
  import type { TrackDto } from '$lib/bindings/TrackDto';
  import type { MenuExtra } from '$lib/nav.svelte';
  import { getContext } from 'svelte';
  import { SELECT_LIST, selection, type SelectList } from '$lib/selection.svelte';
  import Icon from './Icon.svelte';
  import IconButton from './IconButton.svelte';
  import PlayingMark from './PlayingMark.svelte';
  import Thumb from './Thumb.svelte';

  const MISSING_HINT = 'This file is missing: moved, renamed, deleted, or its drive is not connected.';

  /**
   * `index`: the row's place in its list (0-based); it shows as a number that turns into a play mark on hover. `stamp`
   * shows instead of the number (History: the time of day it was played) and is read out after the artist, as "played at
   * <stamp>" unless `spoken` says otherwise (a count of plays). `mark`: a
   * search query whose words are marked in the title. `selectKey`: the row's key in its list, when its list lets songs be
   * selected together (`TrackList`).
   */
  let { track, onplay, index, stamp, spoken, mark, extras, selectKey }: { track: TrackDto; onplay: () => void; index?: number; stamp?: string; spoken?: string; mark?: string; extras?: MenuExtra[]; selectKey?: string } = $props();
  const list = getContext<SelectList | undefined>(SELECT_LIST);
  const canSelect = $derived(!!list && selectKey !== undefined);
  const selecting = $derived(canSelect && selection.activeIn(list));
  const selected = $derived(canSelect && selection.has(list, selectKey!));
  // The song menu offers to select the row: the way to start on a touch screen and from the keyboard.
  const menuExtras = $derived<MenuExtra[] | undefined>(
    canSelect ? [...(extras ?? []), { label: selected ? 'Deselect' : 'Select', icon: 'check', run: () => selection.toggle(list!, selectKey!) }] : extras,
  );

  function onclick(e: MouseEvent) {
    if (canSelect && selection.click(list, selectKey!, e)) return;
    onplay();
  }
  function onkeydown(e: KeyboardEvent) {
    // Ctrl+A on a row takes every song of its list.
    if (canSelect && (e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'a') {
      e.preventDefault();
      selection.all(list!);
    }
  }
  const liked = $derived(library.isLiked(track.key));
  // A song on this PC whose file is gone says so, before it is played and skipped.
  const missing = $derived(availability.isMissing(track.key));
  $effect(() => {
    void availability.epoch;
    availability.want(track.key);
  });
  // The song that is playing is marked in every list it appears in, not only in the queue.
  const current = $derived(player.shown?.track.key === track.key);

  // Right-click (or the menu key) anywhere on the row opens the same menu as its "more" button.
  function openMenu(e: MouseEvent) {
    // A right-click leaves focus where it was: the menu gives it back to this row when it closes.
    openTrackMenu(track, { event: e, opener: (e.currentTarget as HTMLElement).querySelector<HTMLElement>('.trow-main'), extras: menuExtras });
  }
</script>

<!-- A table row: place, small cover, title, artist (its own column when the list is wide), length. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<li class="trow" data-current={current} data-missing={missing} data-selected={selected || undefined} oncontextmenu={openMenu} use:reveal>
  <!-- Shift and a click selects a run of rows: the press must not also select the text between them. -->
  <button class="trow-main" {onclick} {onkeydown} onmousedown={(e) => { if (e.shiftKey && canSelect) e.preventDefault(); }} aria-pressed={selecting ? selected : undefined} title={missing ? MISSING_HINT : undefined}>
    <span class="trow-idx" aria-hidden="true">
      {#if selecting}
        <span class="sel-box" data-on={selected || undefined}>{#if selected}<Icon name="check" size={14} />{/if}</span>
      {:else if current}
        <PlayingMark playing={player.isPlaying} />
      {:else}
        {#if stamp}<span class="when-rest trow-stamp nums">{stamp}</span>{:else if index !== undefined}<span class="when-rest">{index + 1}</span>{/if}
        <span class="when-hover"><Icon name="play" size={14} fill /></span>
      {/if}
    </span>
    <Thumb src={track.thumbnail} seed={track.key} size={isPhone() ? 48 : 40} rounded="r-sm" />
    <span class="trow-text">
      <span class="trow-title" dir="auto">{#if mark}{#each highlight(titleOf(track), mark) as p, i (i)}{#if p.hit}<mark class="hit">{p.text}</mark>{:else}{p.text}{/if}{/each}{:else}{titleOf(track)}{/if}</span>
      <span class="trow-artist" dir="auto">{missing ? `File missing · ${artistOf(track)}` : artistOf(track)}</span>{#if stamp}<span class="sr-only">, {spoken ?? `played at ${stamp}`}</span>{/if}
    </span>
    <span class="trow-time">{formatTime(track.durationMs)}</span>
  </button>
  <span class="trow-actions" data-liked={liked} use:popOnChange={liked}>
    <IconButton icon="heart" class="like" iconSize={18} fill={liked} pressed={liked} label={liked ? `Unlike ${titleOf(track)}` : `Like ${titleOf(track)}`} onclick={() => library.toggleLike(track)} />
  </span>
  <span class="trow-actions">
    <IconButton icon="more" iconSize={18} label="More options for {titleOf(track)}" onclick={(e) => openTrackMenu(track, { button: e.currentTarget, extras: menuExtras })} />
  </span>
</li>
