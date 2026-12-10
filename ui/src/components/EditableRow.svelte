<script lang="ts">
  import Veil from './Veil.svelte';
  import type { Snippet } from 'svelte';
  import type { HTMLLiAttributes } from 'svelte/elements';
  import { availability } from '$lib/availability.svelte';
  import { artistOf, formatTime, titleOf } from '$lib/format';
  import { openTrackMenu } from '$lib/menu';
  import type { MenuExtra } from '$lib/nav.svelte';
  import { MOTION, listChangeMs, motionPx, reveal } from '$lib/motion';
  import { fly } from 'svelte/transition';
  import { cubicIn, expoOut } from 'svelte/easing';
  import type { TrackDto } from '$lib/bindings/TrackDto';
  import Thumb from './Thumb.svelte';
  import Icon from './Icon.svelte';
  import { getContext } from 'svelte';
  import { SELECT_LIST, selection, type SelectList } from '$lib/selection.svelte';

  type Props = Omit<HTMLLiAttributes, 'class' | 'children' | 'onplay'> & {
    track: TrackDto;
    /** Shows a place number before the cover. */
    index?: number;
    /** Replaces the artist line, in the accent colour ("Now playing", "Loading"). */
    status?: string;
    /** Hide the song under a spoiler veil until it is pressed (Queue: "Hide what's next"). */
    veiled?: { seed: string; detail: string; onreveal: () => void };
    /** When the song starts (Queue: "3:42 PM" or "in 12 min"), shown over its length. */
    when?: string;
    current?: boolean;
    /** Where a dragged row would land relative to this one. */
    over?: 'above' | 'below' | null;
    dragging?: boolean;
    onplay: () => void;
    handle?: Snippet;
    actions: Snippet;
    coverSize?: number;
    /** Lines this list adds to the song's menu ("Remove from queue"). */
    menuExtras?: MenuExtra[] | (() => MenuExtra[]);
    /** The row is an entry of the queue (the menu then offers to move it, not to add it again). */
    inQueue?: boolean;
    /** The row's key in its list, when its list lets songs be selected together (a playlist). */
    selectKey?: string;
  };

  // The row of the queue, of Up next in Now Playing and of a playlist: a handle, the song, and its own buttons.
  let { track, index, status = '', when, veiled, current = false, over = null, dragging = false, onplay, handle, actions, coverSize = 40, menuExtras = [], inQueue = false, selectKey, ...rest }: Props = $props();

  const list = getContext<SelectList | undefined>(SELECT_LIST);
  const canSelect = $derived(!!list && selectKey !== undefined && !veiled);
  const selecting = $derived(canSelect && selection.activeIn(list));
  const selected = $derived(canSelect && selection.has(list, selectKey!));
  const extrasNow = (): MenuExtra[] => {
    const own = typeof menuExtras === 'function' ? menuExtras() : menuExtras;
    return canSelect ? [...own, { label: selected ? 'Deselect' : 'Select', icon: 'check', run: () => selection.toggle(list!, selectKey!) }] : own;
  };
  function onclick(e: MouseEvent) {
    if (canSelect && selection.click(list, selectKey!, e)) return;
    onplay();
  }
  function onkeydown(e: KeyboardEvent) {
    if (canSelect && (e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'a') {
      e.preventDefault();
      selection.all(list!);
    }
  }

  // A song on this PC whose file is gone says so, before it is played and skipped.
  const missing = $derived(availability.isMissing(track.key));
  $effect(() => {
    void availability.epoch;
    availability.want(track.key);
  });

  // Right-click (or the menu key) on the row opens the song's menu, as the "more" button of a list row does.
  function openMenu(e: MouseEvent) {
    openTrackMenu(track, { event: e, opener: (e.currentTarget as HTMLElement).querySelector<HTMLElement>('.row-edit-main'), extras: extrasNow(), queue: inQueue });
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<li class="row-edit" data-current={current} data-missing={missing} data-selected={selected || undefined} data-over={over} data-dragging={dragging} data-veiled={veiled ? '' : undefined} oncontextmenu={veiled ? undefined : openMenu}
  use:reveal
  in:fly={{ y: motionPx(8), duration: listChangeMs(MOTION.base), easing: expoOut }}
  out:fly={{ x: motionPx(-24), duration: listChangeMs(MOTION.exit), easing: cubicIn }}
  {...rest}>
  {@render handle?.()}
  {#if veiled}
    <Veil seed={veiled.seed} hint="Still to come" detail={veiled.detail} onreveal={veiled.onreveal} />
    {#if when}<span class="trow-time has-when"><span class="row-when nums">{when}</span></span>{/if}
  {:else}
    <button class="row-edit-main" {onclick} {onkeydown} onmousedown={(e) => { if (e.shiftKey && canSelect) e.preventDefault(); }} aria-pressed={selecting ? selected : undefined} title={missing ? 'This file is missing: moved, renamed, deleted, or its drive is not connected.' : undefined}>
      {#if selecting}
        <span class="w-6 shrink-0 grid place-items-center" aria-hidden="true"><span class="sel-box" data-on={selected || undefined}>{#if selected}<Icon name="check" size={14} />{/if}</span></span>
      {:else if index !== undefined}<span class="t-caption muted nums w-6 shrink-0 text-center" aria-hidden="true">{index + 1}</span>{/if}
      <Thumb src={track.thumbnail} seed={track.key} size={coverSize} rounded="r-sm" />
      <span class="min-w-0 flex-1">
        <span class="trow-title block" dir="auto" class:accent-text={current}>{titleOf(track)}</span>
        <span class="trow-artist block" dir="auto" style={status ? 'color:var(--accent-ink)' : undefined}>{status || (missing ? `File missing · ${artistOf(track)}` : artistOf(track))}</span>
      </span>
      <span class="trow-time" class:has-when={!!when}>{#if when}<span class="row-when nums">{when}</span>{/if}{formatTime(track.durationMs)}</span>
    </button>
  {/if}
  {@render actions()}
</li>
