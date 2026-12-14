<script lang="ts">
  import { songs } from '$lib/format';
  import { untrack } from 'svelte';
  import { nav, type LibraryTab } from '$lib/nav.svelte';
  import { DESTINATIONS } from '$lib/destinations';
  import { library } from '$lib/library.svelte';
  import { player } from '$lib/player.svelte';
  import { network } from '$lib/network.svelte';
  import { prefs } from '$lib/prefs.svelte';
  import { newPlaylist, openPlaylistMenu } from '$lib/actions';
  import { flipList } from '$lib/flip';
  import type { AudioCacheDto } from '$lib/bindings/AudioCacheDto';
  import Icon from './Icon.svelte';
  import IconButton from './IconButton.svelte';
  import Logo from './Logo.svelte';
  import Thumb from './Thumb.svelte';

  // The sidebar of a wide window: the name and what the player is doing, the four places, your playlists (the library's
  // own first) and, at the foot, what is kept on this PC to play offline, Settings and About. The search is on the top bar. A narrow
  // window has the navigation island instead (`Island.svelte`).
  let { layout }: { layout: 'rail' } = $props();
  const folded = $derived(prefs.sideCollapsed);
  network.watch();

  // The library's own shelves: each opens Library on its tab.
  const SHELVES: { tab: LibraryTab; label: string; icon: string }[] = [
    { tab: 'liked', label: 'Liked songs', icon: 'heart' },
    { tab: 'albums', label: 'Albums', icon: 'album' },
    { tab: 'artists', label: 'Artists', icon: 'user' },
    { tab: 'history', label: 'Recently played', icon: 'clock' },
    { tab: 'device', label: 'On this device', icon: 'monitor' },
  ];
  function showShelf(tab: LibraryTab) {
    nav.libraryTab = tab;
    nav.go('library');
  }
  const onShelf = (tab: LibraryTab) => nav.route === 'library' && nav.libraryTab === tab;
  const likedCount = $derived(library.snapshot.likedKeys.length);

  // What is kept to play offline. Read at start and again when the song changes (a played song may have been kept).
  let cache = $state<AudioCacheDto | null>(null);
  $effect(() => {
    void player.shown?.track.key;
    void library.revision;
    const b = library.backend;
    if (b) void b.audioCacheGet().then((c) => (cache = c)).catch(() => {});
  });
  const size = (mb: number) => (mb >= 1024 ? `${+(mb / 1024).toFixed(1)} GB` : `${mb} MB`);
  const keptLine = $derived(
    !cache ? '' : cache.limitMb === 0 ? 'Off' : `${songs(cache.songs)} · ${size(cache.usedMb)}`,
  );
  const keptShare = $derived(cache && cache.limitMb > 0 ? Math.min(1, cache.usedMb / cache.limitMb) : 0);

  // The pill behind the chosen place slides to the next one. It is placed once without animating (so it does not
  // sweep in from the corner on load) and animates from then on; on a page that is no place (a search) it fades out.
  // Every place is the same height, so the pill only moves (a transform), it is never resized.
  let list = $state<HTMLElement>();
  let bar = $state({ y: 0, shown: false, armed: false });
  $effect(() => {
    void nav.route;
    const el = list?.querySelector<HTMLElement>('[aria-current="page"]');
    untrack(() => {
      if (!el) {
        bar.shown = false;
        return;
      }
      bar.y = el.offsetTop;
      bar.shown = true;
      if (!bar.armed) requestAnimationFrame(() => (bar.armed = true));
    });
  });
</script>

{#if layout === 'rail'}
  <!-- The sidebar: the name, the four places, your library, your playlists and what is kept offline. It folds to icons. -->
  <nav class="rail side" aria-label="Main" data-layout="rail" data-folded={folded ? '' : undefined}>
    <div class="side-head">
      <button class="rail-brand" title="Pyxee" aria-label="Pyxee, home" onclick={() => nav.go('home')}>
        <span class="side-logo"><Logo size={28} /></span>
        <span class="side-id">
          <span class="side-word">Pyxee</span>
        </span>
      </button>
      <IconButton icon="panel" iconSize={18} label={folded ? 'Unfold the sidebar' : 'Fold the sidebar'} pressed={folded} onclick={() => prefs.setSideCollapsed(!folded)} />
    </div>
    <ul class="rail-list" bind:this={list}>
      {#each DESTINATIONS as it (it.route)}
        <li>
          <button class="rail-item" title={it.label} data-toss-dest={it.route === 'queue' ? '' : undefined} aria-current={nav.route === it.route ? 'page' : undefined} onclick={() => nav.go(it.route)}>
            <span class="rail-icon"><Icon name={it.icon} size={20} /></span><span class="rail-label">{it.label}</span>
          </button>
        </li>
      {/each}
      <li class="rail-indicator" aria-hidden="true" data-shown={bar.shown} data-armed={bar.armed} style="--ind-y:{bar.y}px"></li>
    </ul>
    <div class="side-scroll" data-scroll>
      <div class="side-lib side-collection" role="group" aria-label="Your collection">
        <p class="side-lib-head">Collection</p>
        <ul class="side-lib-list">
          {#each SHELVES as sh (sh.tab)}
            <li>
              <button class="side-pl side-shelf" title={sh.label} aria-current={onShelf(sh.tab) ? 'page' : undefined} onclick={() => showShelf(sh.tab)}>
                <span class="side-pl-art side-shelf-art" data-shelf={sh.tab}><Icon name={sh.icon} size={18} fill={sh.tab === 'liked'} /></span>
                <span class="side-pl-text">
                  <span class="side-pl-name">{sh.label}</span>
                  {#if sh.tab === 'liked'}<span class="side-pl-sub nums">{songs(likedCount)}</span>{/if}
                </span>
              </button>
            </li>
          {/each}
        </ul>
      </div>
      <div class="side-lib" role="group" aria-label="Your playlists">
        <div class="side-lib-top">
          <p class="side-lib-head">Playlists</p>
          <IconButton icon="plus" iconSize={18} label="Create a new playlist" disabled={!library.backend} onclick={newPlaylist} />
        </div>
        <ul class="side-lib-list" use:flipList>
          {#each library.playlists as p (p.id)}
            <li oncontextmenu={(e) => openPlaylistMenu(p, { event: e })}>
              <button class="side-pl" title={p.name} aria-current={nav.route === 'playlist' && nav.playlistId === p.id ? 'page' : undefined} onclick={() => nav.openPlaylist(p.id)}>
                <span class="side-pl-art"><Thumb src={p.thumbnail} seed={`playlist:${p.id}`} size={40} fill rounded="r-sm" /></span>
                <span class="side-pl-text"><span class="side-pl-name" dir="auto">{p.name}</span><span class="side-pl-sub nums">{songs(p.trackCount)}</span></span>
              </button>
            </li>
          {/each}
          <li>
            <button class="side-pl side-new" title="Create playlist" onclick={newPlaylist} disabled={!library.backend}>
              <span class="side-pl-art side-new-art"><Icon name="plus" size={18} /></span>
              <span class="side-pl-text"><span class="side-pl-name">Create playlist</span></span>
            </button>
          </li>
        </ul>
      </div>
    </div>
    <div class="side-foot">
      <button class="side-kept" title="Offline songs" data-online={network.online} onclick={() => showShelf('downloads')} aria-current={onShelf('downloads') ? 'page' : undefined}>
        <span class="side-kept-icon"><Icon name={network.online ? 'download' : 'offline'} size={18} /></span>
        <span class="side-kept-text">
          <span class="side-kept-label">{network.online ? 'Offline songs' : "You're offline"}</span>
          {#if keptLine}<span class="side-kept-sub nums">{keptLine}</span>{/if}
          {#if keptShare > 0}<span class="side-kept-meter" aria-hidden="true"><i style="transform: scaleX({keptShare})"></i></span>{/if}
        </span>
      </button>
      <button class="rail-item side-foot-item" title="Settings" onclick={() => (nav.themeSheetOpen = true)}>
        <span class="rail-icon"><Icon name="settings" size={20} /></span><span class="rail-label">Settings</span>
      </button>
      <button class="rail-item side-foot-item" title="About" onclick={() => (nav.aboutOpen = true)}>
        <span class="rail-icon"><Icon name="info" size={20} /></span><span class="rail-label">About</span>
      </button>
    </div>
  </nav>
{/if}
