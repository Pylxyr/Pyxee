<script lang="ts">
  import { player, describeFailure } from '$lib/player.svelte';
  import { nav } from '$lib/nav.svelte';
  import { openByDrag } from '$lib/sheet';
  import { swipeToSkip } from '$lib/swipe';
  import { isPhone } from '$lib/platform.svelte';
  import { artistOf, titleOf } from '$lib/format';
  import { openTrackMenu } from '$lib/menu';
  import { queueMenu } from '$lib/actions';
  import Button from './Button.svelte';
  import IconButton from './IconButton.svelte';
  import PlayButton from './PlayButton.svelte';
  import Seek from './Seek.svelte';
  import SeekWake from './SeekWake.svelte';
  import Thumb from './Thumb.svelte';

  // The player of a narrow window: one strip at the foot of the window, with the seek line along its top edge.
  const entry = $derived(player.shown);

  // The bar's empty space opens the queue; the buttons and sliders in it keep their own jobs.
  function openQueue(e: MouseEvent) {
    if ((e.target as HTMLElement).closest('button, input, [role="slider"]')) return;
    nav.go('queue');
  }
</script>

{#if entry}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="dock" data-testid="player-bar" onclick={openQueue} use:openByDrag>
    <div class="dock-seek">
      <Seek positionMs={player.positionMs} durationMs={player.durationMs} onseek={player.seek} accent label="Seek" />
      <SeekWake songKey={entry.track.key} />
    </div>
    <!-- On a phone the song can be swiped aside: left for the next one, right for the one before (swipe.ts). -->
    <button class="dock-song flex min-w-0 flex-1 items-center gap-3 text-left" aria-label="Open Now Playing" use:swipeToSkip={{ enabled: () => isPhone() && !player.failure, onskip: (s) => void (s === 'next' ? player.next() : player.previous()) }} onclick={() => nav.openNowPlaying()} oncontextmenu={(ev) => { ev.stopPropagation(); openTrackMenu(entry.track, { event: ev, opener: ev.currentTarget, extras: queueMenu(entry), queue: true }); }}>
      <span class="flex shrink-0" data-np-source><Thumb src={entry.track.thumbnail} seed={entry.track.key} size={isPhone() ? 48 : 44} rounded="r-md" /></span>
      <span class="min-w-0">
        <span class="t-strong block truncate" dir="auto">{titleOf(entry.track)}</span>
        {#if player.failure}
          <span class="t-caption fail-in block truncate accent-text" role="alert">{describeFailure(player.failure, player.revival)}</span>
        {:else}
          <span class="t-caption muted block truncate" dir="auto">{artistOf(entry.track)}</span>
        {/if}
      </span>
    </button>
    {#if player.failure}
      <Button variant="primary" size="sm" onclick={player.retry}>{player.revival ? 'Retry now' : 'Retry'}</Button>
    {/if}
    <!-- A phone swipes the song aside for the one before: the button is left out there to give the title room. -->
    {#if !isPhone()}<IconButton icon="prev" label="Previous" size="lg" strong iconSize={24} onclick={player.previous} />{/if}
    <PlayButton />
    <IconButton icon="next" label="Next" size="lg" strong iconSize={24} onclick={player.next} />
  </div>
{/if}
