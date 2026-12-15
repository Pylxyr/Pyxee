<script lang="ts">
  import { songs } from '$lib/format';
  import Select from './Select.svelte';
  import { library } from '$lib/library.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { messageOf } from '$lib/backend';
  import { thisDevice } from '$lib/platform.svelte';
  import type { AudioCacheDto } from '$lib/bindings/AudioCacheDto';
  import Button from './Button.svelte';
  import SectionHead from './SectionHead.svelte';
  import OfflineStatus from './OfflineStatus.svelte';
  import { LIKED_LIST, offlineLists } from '$lib/offline.svelte';
  import { nav } from '$lib/nav.svelte';

  const size = (mb: number) => (mb >= 1024 ? `${+(mb / 1024).toFixed(2)} GB` : `${mb} MB`);

  // Off, then 64, 128 and 256 MB, then every 256 MB up to 4 GB (the most the app allows).
  const STEPS = [0, 64, 128, ...Array.from({ length: 16 }, (_, i) => (i + 1) * 256)];
  const LIMITS: { mb: number; label: string }[] = STEPS.map((mb) => ({ mb, label: mb === 0 ? 'Off' : size(mb) }));

  let cache = $state<AudioCacheDto | null>(null);

  // Read when the page opens, and again as kept lists download: what plays meanwhile is kept too.
  $effect(() => {
    const b = library.backend;
    void offlineLists.status?.lists.reduce((n, l) => n + l.kept, 0);
    if (!b) return;
    const refresh = () => void b.audioCacheGet().then((c) => (cache = c)).catch((e) => snackbar.push(messageOf(e)));
    refresh();
    const timer = setInterval(refresh, 30000);
    return () => clearInterval(timer);
  });
  $effect(() => {
    void library.backend;
    void offlineLists.follow();
  });

  /** The lists kept offline, by name; a playlist the library has not named yet waits for it. */
  const keptLists = $derived(
    (offlineLists.status?.lists ?? []).flatMap((l) => {
      if (l.list === LIKED_LIST) return [{ id: l.list, name: 'Liked songs', open: () => { nav.libraryTab = 'liked'; } }];
      const p = library.playlists.find((x) => `playlist:${x.id}` === l.list);
      return p ? [{ id: l.list, name: p.name, open: () => nav.openPlaylist(p.id) }] : [];
    }),
  );

  const limits = $derived(cache && !LIMITS.some((l) => l.mb === cache!.limitMb) ? [...LIMITS, { mb: cache.limitMb, label: size(cache.limitMb) }] : LIMITS);

  async function setLimit(mb: number) {
    try {
      cache = await library.backend!.audioCacheSetLimit(mb);
      if (mb === 0 && keptLists.length > 0) snackbar.push('Offline songs are off, so the lists kept offline are not downloaded either.');
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  async function clear() {
    try {
      cache = await library.backend!.audioCacheClear();
      snackbar.push(keptLists.length > 0 ? 'Played songs and kept lyrics removed. The lists kept offline stay.' : 'Kept songs and their lyrics removed.');
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }
</script>

<section class="flex max-w-xl flex-col gap-4" aria-label="Offline songs">
  {#if cache?.requestStatus}<p class="muted" role="status">{cache.requestStatus}</p>{/if}
  <div class="flex flex-col gap-1">
    <p class="muted">
      Songs you play are kept on {thisDevice()}, so they play again at once, without the network and when YouTube does not answer. The songs you
      played longest ago are removed first when the limit is reached.
    </p>
    <p class="muted t-caption">The lyrics you open are kept with them, so they show again without the network too. With the limit Off, no lyrics are kept either.</p>
    <p class="muted t-caption">Choose Keep offline on Liked songs or a playlist to download all its songs ahead of time. They stay within the limit, and the songs you only played make room for them first.</p>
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
    <div><Button onclick={clear} disabled={cache.limitMb === 0}>{keptLists.length > 0 ? 'Remove played songs' : 'Remove kept songs'}</Button></div>
  {/if}
  {#if keptLists.length > 0}
    <section aria-label="Kept offline" class="flex flex-col gap-2">
      <SectionHead>Kept offline</SectionHead>
      <ul class="flex flex-col gap-3">
        {#each keptLists as l (l.id)}
          <li class="flex items-start gap-3">
            <div class="flex min-w-0 flex-1 flex-col gap-1">
              <button type="button" class="btn-link self-start truncate text-left" onclick={l.open}>{l.name}</button>
              <OfflineStatus list={l.id} />
            </div>
            <Button size="sm" variant="quiet" onclick={() => void offlineLists.toggle(l.id, l.name)} aria-label="Stop keeping {l.name} offline">Stop</Button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</section>
