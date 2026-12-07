<script lang="ts">
  import type { TrackDto } from '$lib/bindings/TrackDto';
  import { coverColors, knownCoverColors } from '$lib/color';
  import { formatTime, hueFor, titleOf } from '$lib/format';
  import { library } from '$lib/library.svelte';
  import { player } from '$lib/player.svelte';

  /**
   * A playlist's spine: one segment per song, as wide as the song is long and in its cover's colour, so the list's
   * shape (long and short, warm and cold, where it turns) shows at a glance. A press plays from that song; the one
   * playing is raised. It repeats the list below for the pointer, so it is hidden from assistive technology and the
   * keyboard (the list is the way in for those).
   *
   * Colours: the first `READ_MAX` covers are read one after another (small thumbnails, the same ones the rows show);
   * any other, or one not read yet, takes a hue from its key.
   */
  let { tracks, onplay }: { tracks: TrackDto[]; onplay: (index: number) => void } = $props();

  const READ_MAX = 60;
  /** From this many songs the segments touch and may be 1 px wide, so a long list still fits on one line. */
  const DENSE_FROM = 120;
  let colors = $state.raw<Record<string, string>>({});
  $effect(() => {
    const urls = [...new Set(tracks.slice(0, READ_MAX).flatMap((t) => (t.thumbnail ? [t.thumbnail] : [])))];
    const b = library.backend;
    let stopped = false;
    void (async () => {
      for (const u of urls) {
        if (stopped) return;
        const known = knownCoverColors(u) ?? (await coverColors(u, b ? (x) => b.coverBytes(x) : undefined).catch(() => null));
        if (stopped) return;
        if (known) colors = { ...colors, [u]: known.a };
      }
    })();
    return () => {
      stopped = true;
    };
  });
  const colorOf = (t: TrackDto) => (t.thumbnail && colors[t.thumbnail]) || `hsl(${hueFor(t.key)} 42% 52%)`;
  const playing = $derived(player.shown?.track.key ?? null);
</script>

<div class="spine" aria-hidden="true" data-testid="spine" data-dense={tracks.length > DENSE_FROM ? '' : undefined}>
  {#each tracks as t, i (`${i}:${t.key}`)}
    <button
      class="spine-seg"
      tabindex="-1"
      aria-label={titleOf(t)}
      title="{titleOf(t)} · {formatTime(t.durationMs)}"
      data-current={t.key === playing ? '' : undefined}
      style:flex-grow={Math.max(30_000, t.durationMs ?? 180_000)}
      style:background={colorOf(t)}
      onclick={() => onplay(i)}
    ></button>
  {/each}
</div>

<style>
  .spine {
    display: flex;
    align-items: flex-end;
    gap: 2px;
    height: 22px;
    margin: 4px 0 16px;
  }
  .spine {
    overflow: hidden;
  }
  .spine[data-dense] {
    gap: 0;
  }
  .spine[data-dense] .spine-seg {
    min-width: 1px;
    border-radius: 0;
  }
  .spine-seg {
    flex-basis: 0;
    min-width: 3px;
    height: 10px;
    border-radius: 3px;
    transition: height var(--dur-fast) var(--ease-out);
  }
  .spine-seg:hover {
    height: 16px;
  }
  .spine-seg[data-current] {
    height: 22px;
    box-shadow: 0 0 0 2px var(--bg), 0 0 0 3px var(--fg);
  }
  @media (prefers-reduced-motion: reduce) {
    .spine-seg {
      transition: none;
    }
  }
</style>
