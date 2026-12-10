<script lang="ts">
  import type { Shelf } from '$lib/explore.svelte';
  import { coverColorsOf } from '$lib/covercolors.svelte';
  import { heroTones } from '$lib/color';
  import { titleOf } from '$lib/format';
  import { player } from '$lib/player.svelte';
  import { playPick, playWithRelated } from '$lib/radio';
  import Button from './Button.svelte';
  import CoverGrid from './CoverGrid.svelte';
  import Icon from './Icon.svelte';
  import SectionHead from './SectionHead.svelte';
  import Skeleton from './Skeleton.svelte';
  import Thumb from './Thumb.svelte';

  /**
   * One "Because you liked / played" shelf of Explore, drawn around the song it grew from: the seed's cover sits at the
   * left of a band washed in that cover's colour (so each shelf looks like where it came from, not like the next one),
   * and pressing it starts a radio from the seed. The suggestions are covers to the right.
   */
  let { shelf, onretry }: { shelf: Shelf; onretry: () => void } = $props();

  const colors = coverColorsOf(() => shelf.seed.thumbnail ?? null);
  const tone = $derived(colors.value ? heroTones(colors.value).a : null);
</script>

<section class="seed-shelf min-w-0" style:--seed={tone} data-tinted={tone ? '' : undefined}>
  <button class="seed-cover" aria-label="Start a radio from {titleOf(shelf.seed)}" onclick={() => void playWithRelated(shelf.seed)}>
    <Thumb src={shelf.seed.thumbnail} seed={shelf.seed.key} size={176} fill rounded="r-md" />
    <span class="seed-radio" aria-hidden="true"><Icon name="radio" size={16} /></span>
  </button>
  <div class="seed-body min-w-0">
    <SectionHead count={shelf.status === 'ready' ? shelf.tracks.length : null}>
      <span class="seed-why">{shelf.reason === 'liked' ? 'Because you liked' : 'Because you played'}</span>{' '}<span class="seed-title" dir="auto">{titleOf(shelf.seed)}</span>
      {#snippet actions()}
        {#if shelf.status === 'ready' && shelf.tracks.length > 0}
          <Button variant="primary" size="sm" aria-label="Play {shelf.title}" onclick={() => player.playTracks(shelf.tracks, 0)}>Play all</Button>
        {/if}
      {/snippet}
    </SectionHead>
    {#if shelf.status === 'loading'}
      <Skeleton rows={2} />
    {:else if shelf.status === 'error'}
      <p class="notice" role="status">
        Couldn't load this shelf. {shelf.error}
        <button class="btn-link ml-2" onclick={onretry}>Try again</button>
      </p>
    {:else if shelf.tracks.length === 0}
      <p class="muted">Nothing new to suggest here yet.</p>
    {:else}
      <CoverGrid label={shelf.title} tracks={shelf.tracks} onplay={(i) => void playPick(shelf.tracks, i)} />
    {/if}
  </div>
</section>

<style>
  /* Each shelf its own band, apart from the one before; the seed's cover grows with the window, and the heading starts
     level with the cover's top (no section gap above it inside the band). */
  .seed-shelf {
    --seed-size: clamp(120px, 9vw, 176px);
    display: grid;
    grid-template-columns: var(--seed-size) minmax(0, 1fr);
    gap: clamp(20px, 2vw, 32px);
    align-items: start;
    margin-top: 40px;
    padding: clamp(16px, 1.6vw, 28px);
    border-radius: var(--r-lg);
  }
  .seed-shelf + :global(.seed-shelf) {
    margin-top: 24px;
  }
  .seed-body :global(.section-head) {
    margin-top: 0;
  }
  .seed-shelf[data-tinted] {
    background: linear-gradient(100deg, color-mix(in oklab, var(--seed) 24%, transparent), transparent 72%);
  }
  .seed-cover {
    position: relative;
    display: block;
    width: var(--seed-size);
    aspect-ratio: 1;
    border-radius: var(--r-md);
    box-shadow: 0 10px 28px -12px color-mix(in oklab, var(--seed, #000) 70%, transparent);
    transition: transform var(--dur-fast) var(--ease);
  }
  .seed-cover:hover {
    transform: translateY(-2px);
  }
  .seed-cover:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: 3px;
  }
  .seed-radio {
    position: absolute;
    right: 6px;
    bottom: 6px;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 999px;
    background: var(--fg);
    color: var(--on-fg);
  }
  .seed-why {
    display: block;
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .seed-title {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* A narrow page keeps the cover small and beside the heading rather than in a column of its own. */
  @media (max-width: 699px) {
    .seed-shelf {
      --seed-size: 64px;
      gap: 12px;
      margin-top: 28px;
      padding: 12px;
    }
    .seed-radio {
      width: 22px;
      height: 22px;
      right: 3px;
      bottom: 3px;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .seed-cover {
      transition: none;
    }
    .seed-cover:hover {
      transform: none;
    }
  }
</style>
