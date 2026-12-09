<script lang="ts">
  import { songs } from '$lib/format';
  import Select from './Select.svelte';
  import { library } from '$lib/library.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { messageOf } from '$lib/backend';
  import { thisDevice } from '$lib/platform.svelte';
  import type { AudioCacheDto } from '$lib/bindings/AudioCacheDto';
  import Button from './Button.svelte';

  const size = (mb: number) => (mb >= 1024 ? `${+(mb / 1024).toFixed(2)} GB` : `${mb} MB`);

  // Off, then 64, 128 and 256 MB, then every 256 MB up to 4 GB (the most the app allows).
  const STEPS = [0, 64, 128, ...Array.from({ length: 16 }, (_, i) => (i + 1) * 256)];
  const LIMITS: { mb: number; label: string }[] = STEPS.map((mb) => ({ mb, label: mb === 0 ? 'Off' : size(mb) }));

  let cache = $state<AudioCacheDto | null>(null);

  // Read when the page opens: what plays since then has been kept meanwhile.
  $effect(() => {
    const b = library.backend;
    if (!b) return;
    void b.audioCacheGet().then((c) => (cache = c)).catch((e) => snackbar.push(messageOf(e)));
  });

  const limits = $derived(cache && !LIMITS.some((l) => l.mb === cache!.limitMb) ? [...LIMITS, { mb: cache.limitMb, label: size(cache.limitMb) }] : LIMITS);

  async function setLimit(mb: number) {
    try {
      cache = await library.backend!.audioCacheSetLimit(mb);
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  async function clear() {
    try {
      cache = await library.backend!.audioCacheClear();
      snackbar.push('Kept songs and their lyrics removed.');
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }
</script>

<section class="flex max-w-xl flex-col gap-4" aria-label="Offline songs">
  <div class="flex flex-col gap-1">
    <p class="muted">
      Songs you play are kept on {thisDevice()}, so they play again at once, without the network and when YouTube does not answer. The songs you
      played longest ago are removed first when the limit is reached.
    </p>
    <p class="muted t-caption">The lyrics you open are kept with them, so they show again without the network too. With the limit Off, no lyrics are kept either.</p>
  </div>
  {#if cache}
    <div class="flex w-full max-w-60 flex-col gap-1">
      <span>Keep up to</span>
      <Select
        label="Offline songs limit"
        value={String(cache.limitMb)}
        options={limits.map((l) => ({ value: String(l.mb), label: l.label }))}
        onchange={(v) => setLimit(Number(v))}
      />
    </div>
    {#if cache.limitMb > 0}
      <div class="cache-meter" role="meter" aria-label="Space used by kept songs" aria-valuemin={0} aria-valuemax={cache.limitMb} aria-valuenow={Math.min(cache.usedMb, cache.limitMb)}>
        <span style:transform="scaleX({Math.min(1, cache.usedMb / cache.limitMb)})"></span>
      </div>
    {/if}
    <p role="status">
      {#if cache.limitMb === 0}
        Nothing is kept.
      {:else}
        {songs(cache.songs)} kept, {size(cache.usedMb)} of {size(cache.limitMb)}.
      {/if}
    </p>
    <!-- Lyrics can be kept while no song is (a file's lyrics, say), so only "Off", which keeps neither, has nothing to remove. -->
    <div><Button onclick={clear} disabled={cache.limitMb === 0}>Remove kept songs</Button></div>
  {/if}
</section>
