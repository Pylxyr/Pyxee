<script lang="ts">
  import { untrack } from 'svelte';
  import { fly } from 'svelte/transition';
  import { expoOut } from 'svelte/easing';
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { player } from '$lib/player.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { messageOf } from '$lib/backend';
  import { songs } from '$lib/format';
  import { feel } from '$lib/haptics';
  import { MOTION, motionMs, motionPx } from '$lib/motion';
  import { selection, type SelectAction } from '$lib/selection.svelte';
  import type { TrackDto } from '$lib/bindings/TrackDto';
  import Icon from './Icon.svelte';

  /**
   * What can be done with the songs selected in a list (`selection.svelte.ts`), at the foot of the page while there are
   * any: play them, queue them, add them to a playlist, like them, and what the list itself offers (a playlist: remove).
   */
  const rows = $derived(selection.rows);
  const n = $derived(rows.length);
  const total = $derived(selection.list?.rows().length ?? 0);
  const allLiked = $derived(n > 0 && rows.every((r) => library.isLiked(r.track.key)));

  // Leaving the page or the tab ends the selection: the rows it named are gone from view.
  $effect(() => {
    void nav.route;
    void nav.libraryTab;
    void nav.playlistId;
    untrack(() => selection.clear());
  });
  // A selection whose rows all left the list (unliked elsewhere, the playlist emptied) is over.
  $effect(() => {
    if (selection.list && n === 0) untrack(() => selection.clear());
  });

  function done(message?: string) {
    feel('confirm');
    if (message) snackbar.push(message);
    selection.clear();
  }

  const tracks = (): TrackDto[] => rows.map((r) => r.track);

  async function like() {
    const b = library.backend;
    if (!b) return;
    const on = !allLiked;
    // Only the songs that change, so Undo changes those back and no others.
    const changing = tracks().filter((t) => library.isLiked(t.key) !== on);
    try {
      for (const t of changing) await b.setLiked(t, on);
      feel('confirm');
      snackbar.push(on ? `Liked ${songs(changing.length)}` : `Unliked ${songs(changing.length)}`, {
        action: { label: 'Undo', run: () => void (async () => { for (const t of changing) await b.setLiked(t, !on); })().catch((e) => snackbar.push(messageOf(e))) },
      });
      selection.clear();
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  async function runAction(a: SelectAction) {
    const picked = [...rows];
    selection.clear();
    try {
      await a.run(picked);
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  // Escape ends the selection, unless something above the page (a menu, a sheet) takes it first.
  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape' || n === 0 || e.defaultPrevented) return;
    if (e.target instanceof Element && e.target.closest('[role="dialog"], [role="menu"]')) return;
    selection.clear();
  }
</script>

<svelte:window {onkeydown} />

{#if n > 0}
  <div class="selbar-host" transition:fly={{ y: motionPx(24), duration: motionMs(MOTION.base), easing: expoOut }}>
  <div class="selbar" role="toolbar" aria-label="Selected songs">
    <button class="selbar-close" aria-label="Clear the selection" title="Clear the selection (Esc)" onclick={() => selection.clear()}><Icon name="close" size={18} /></button>
    <span class="selbar-count nums" role="status">{n} selected</span>
    {#if n < total}<button class="selbar-btn" title="Select all" onclick={() => selection.list && selection.all(selection.list)}><Icon name="check" size={18} /><span>Select all</span></button>{/if}
    <span class="selbar-gap"></span>
    <button class="selbar-btn" title="Play" onclick={() => { player.playTracks(tracks(), 0); done(); }}><Icon name="play" size={18} fill /><span>Play</span></button>
    <button class="selbar-btn" title="Play next" onclick={() => { player.playAllNext(tracks()); done(`${songs(n)} will play next`); }}><Icon name="next" size={18} /><span>Play next</span></button>
    <button class="selbar-btn" title="Add to queue" onclick={() => { player.addAllToQueue(tracks()); done(`Added ${songs(n)} to the queue`); }}><Icon name="queue" size={18} /><span>Add to queue</span></button>
    <button class="selbar-btn" title="Add to playlist" onclick={() => (nav.pickTracks = tracks())}><Icon name="list-plus" size={18} /><span>Add to playlist</span></button>
    <button class="selbar-btn" title={allLiked ? 'Unlike' : 'Like'} aria-pressed={allLiked} onclick={like}><Icon name="heart" size={18} fill={allLiked} /><span>{allLiked ? 'Unlike' : 'Like'}</span></button>
    {#each selection.list?.actions ?? [] as a (a.label)}
      <button class="selbar-btn" data-danger={a.danger || undefined} title={a.label} onclick={() => void runAction(a)}><Icon name={a.icon} size={18} /><span>{a.label}</span></button>
    {/each}
  </div>
  </div>
{/if}

<style>
  /* A floating bar at the foot of the page. In a narrow window it takes the place of the navigation island, which steps
     away (and out of the tab order) until the selection ends. */
  :global(.page:has(.selbar-host) .island) {
    visibility: hidden;
    opacity: 0;
    transition:
      opacity var(--dur-fast) var(--ease-out),
      visibility 0s linear var(--dur-fast);
  }
  .selbar-host {
    position: absolute;
    z-index: 30;
    inset-inline: max(12px, var(--page-pad, 16px));
    bottom: calc(12px + env(safe-area-inset-bottom, 0px));
    container: selbar / inline-size;
    pointer-events: none;
  }
  .selbar {
    pointer-events: auto;
    display: flex;
    align-items: center;
    gap: 2px;
    margin-inline: auto;
    max-width: 880px;
    padding: 6px 8px;
    border-radius: var(--r-lg);
    background: var(--fg);
    color: var(--on-fg);
    box-shadow: 0 16px 40px -18px rgb(0 0 0 / 0.55);
  }
  .selbar-count {
    flex: none;
    padding-inline: 4px 8px;
    font-weight: 600;
    white-space: nowrap;
  }
  .selbar-gap {
    flex: 1 1 0;
  }
  .selbar-btn,
  .selbar-close {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
    padding: 0 10px;
    border-radius: var(--r-md);
    color: inherit;
  }
  .selbar-close {
    width: 36px;
    padding: 0;
    justify-content: center;
  }
  .selbar-btn:hover,
  .selbar-close:hover {
    background: color-mix(in oklab, var(--on-fg) 14%, transparent);
  }
  .selbar-btn:focus-visible,
  .selbar-close:focus-visible {
    outline: 2px solid var(--on-fg);
    outline-offset: 1px;
  }
  .selbar-btn[data-danger] {
    color: color-mix(in srgb, #e5484d 78%, var(--on-fg));
  }
  /* A narrow bar keeps the icons and says each action in its tooltip and to assistive technology. */
  @container selbar (max-width: 720px) {
    .selbar-btn {
      width: 36px;
      padding: 0;
      justify-content: center;
    }
    .selbar-btn > span {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }
  }
</style>
