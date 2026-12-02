<script lang="ts">
  import { player, STALE_AFTER_MS } from '$lib/player.svelte';
  import { lyricsStore } from '$lib/lyrics.svelte';
  import { currentLine, currentWord } from '$lib/lyrics';
  import { prefersReducedMotion } from '$lib/motion';

  let { active }: { active: boolean } = $props();

  const track = $derived(player.shown?.track ?? null);
  // Looked up when the tab is showing (and again when the song changes while it is).
  $effect(() => {
    if (active) void lyricsStore.load(track);
  });

  const st = $derived(lyricsStore.state);
  const lyrics = $derived(st.kind === 'ready' && st.key === track?.key ? st.lyrics : null);
  const loading = $derived(!lyrics && track != null && st.kind === 'loading');
  // The line being sung. The position arrives once a second, so between reports the next change is timed here: one
  // timer, set for the moment the next line starts (nothing runs in between, and nothing while paused).
  let index = $state(-1);
  // The word being sung in that line when the lyrics carry word timing (-1: none yet, or no word timing).
  let wordIndex = $state(-1);
  let due = $state(0);
  $effect(() => {
    due;
    if (lyrics?.kind !== 'synced') {
      index = -1;
      wordIndex = -1;
      return;
    }
    void player.positionMs; // a new report re-aligns the clock
    const now = player.estimatedPositionMs();
    const lines = lyrics.lines;
    index = currentLine(lines, now);
    const words = lines[index]?.words;
    wordIndex = words?.length ? currentWord(words, now) : -1;
    // The next change is the next line or, inside a line with word timing, the next word: whichever comes first.
    const nextWord = words?.[wordIndex + 1];
    const next = lines[index + 1];
    const at = Math.min(next?.timeMs ?? Infinity, nextWord?.timeMs ?? Infinity);
    // Reports have stopped (the window was asleep): wait for the next one instead of timing off an old clock.
    if (!player.isPlaying || at === Infinity || player.positionAgeMs() >= STALE_AFTER_MS) return;
    const timer = setTimeout(() => due++, Math.max(0, at - now));
    return () => clearTimeout(timer);
  });

  // Follow the song, unless the user has just scrolled by hand.
  let box = $state<HTMLElement>();
  let handScrolledAt = 0;
  const byHand = () => (handScrolledAt = Date.now());
  $effect(() => {
    if (index < 0 || !box || Date.now() - handScrolledAt < 4000) return;
    // Scrolls this box only (scrollIntoView would scroll every ancestor too), and jumps when motion is reduced.
    const line = box.querySelector<HTMLElement>('[data-current="true"]');
    if (!line || typeof box.scrollTo !== 'function') return;
    const b = box.getBoundingClientRect();
    const r = line.getBoundingClientRect();
    box.scrollTo({ top: box.scrollTop + (r.top - b.top) - (box.clientHeight - r.height) / 2, behavior: prefersReducedMotion() ? 'auto' : 'smooth' });
  });
</script>

<div
  bind:this={box}
  class="max-h-full overflow-y-auto px-3 py-4"
  data-testid="lyrics"
  onwheel={byHand}
  ontouchmove={byHand}
  onpointerdown={byHand}
  role="region"
  aria-label="Lyrics"
>
  {#if !track}
    <p class="muted py-6">Play a song to see its lyrics.</p>
  {:else if loading || !lyrics}
    <p class="muted py-6" role="status">Looking for lyrics…</p>
  {:else if lyrics.kind === 'synced'}
    <ol class="space-y-3 pb-24 pt-2">
      {#each lyrics.lines as line, i (i)}
        <li>
          <button
            class="lyric t-subtitle w-full text-left {i === index ? 'text-fg' : i < index ? 'text-muted/60' : 'text-muted'}"
            style="--d:{index < 0 ? 0 : Math.min(Math.abs(i - index), 4)}"
            data-current={i === index}
            onclick={() => player.seek(line.timeMs)}
          >{#if i === index && line.words?.length}{#each line.words as w, wi (wi)}<span class="lyric-word {wi <= wordIndex ? 'text-fg' : 'text-muted'}" data-sung={wi <= wordIndex}>{w.text}</span>{/each}{:else}{line.text || '♪'}{/if}</button>
        </li>
      {/each}
    </ol>
  {:else if lyrics.kind === 'plain'}
    <p class="t-lead whitespace-pre-wrap py-2 !font-normal">{lyrics.text}</p>
    <p class="t-caption muted mt-4">These lyrics are not timed, so they do not follow the song.</p>
  {:else if lyrics.kind === 'instrumental'}
    <p class="muted py-6">This one is instrumental, so there are no lyrics.</p>
  {:else if lyrics.kind === 'notFound'}
    <p class="muted py-6">No lyrics found for this song.</p>
  {:else}
    <p class="accent-text py-6" role="alert">
      Could not get the lyrics ({lyrics.message}).
      <button class="btn-link ml-2" onclick={() => lyricsStore.retry(track)}>Try again</button>
    </p>
  {/if}
</div>
