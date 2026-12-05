<script lang="ts">
  import { untrack } from 'svelte';
  import { nav } from '$lib/nav.svelte';
  import { tick } from 'svelte';
  import { DESTINATIONS } from '$lib/destinations';
  import { library } from '$lib/library.svelte';
  import { prefs } from '$lib/prefs.svelte';
  import Icon from './Icon.svelte';
  import IconButton from './IconButton.svelte';
  import Logo from './Logo.svelte';
  import Thumb from './Thumb.svelte';
  import TopBar from './TopBar.svelte';

  // One list of places, two shapes. `rail`: the dock beside the page of a wide window, the logo, the four places and Settings. `bar`: the bottom bar of a narrow window.
  let { layout }: { layout: 'rail' | 'bar' } = $props();
  const folded = $derived(prefs.sideCollapsed);

  // A folded sidebar has no search box: its search icon unfolds the sidebar and puts the cursor in the box.
  async function openSearch() {
    prefs.setSideCollapsed(false);
    await tick();
    document.querySelector<HTMLInputElement>('input[data-search-input]')?.focus();
  }
  function showLiked() {
    nav.libraryTab = 'liked';
    nav.go('library');
  }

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
  <!-- The sidebar: the name, the search, the four places, your playlists (Liked songs first) and Settings. It folds to icons. -->
  <nav class="rail side" aria-label="Main" data-layout="rail" data-folded={folded ? '' : undefined}>
    <div class="side-head">
      <button class="rail-brand" title="Pyxee" aria-label="Pyxee, home" onclick={() => nav.go('home')}><Logo size={28} /><span class="side-word">Pyxee</span></button>
      <IconButton icon="panel" iconSize={18} label={folded ? 'Unfold the sidebar' : 'Fold the sidebar'} pressed={folded} onclick={() => prefs.setSideCollapsed(!folded)} />
    </div>
    {#if folded}
      <button class="rail-item side-search" title="Search" aria-label="Search" onclick={openSearch}>
        <span class="rail-icon"><Icon name="search" size={20} /></span>
      </button>
    {:else}
      <TopBar side />
    {/if}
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
    <div class="side-lib" role="group" aria-label="Your playlists">
      <p class="side-lib-head">Playlists</p>
      <ul class="side-lib-list" data-scroll>
        <li>
          <button class="side-pl" title="Liked songs" aria-current={nav.route === 'library' && nav.libraryTab === 'liked' ? 'page' : undefined} onclick={showLiked}>
            <span class="side-pl-art side-pl-liked"><Icon name="heart" size={18} /></span>
            <span class="side-pl-text"><span class="side-pl-name">Liked songs</span><span class="side-pl-sub nums">{library.snapshot.likedKeys.length} {library.snapshot.likedKeys.length === 1 ? 'song' : 'songs'}</span></span>
          </button>
        </li>
        {#each library.playlists as p (p.id)}
          <li>
            <button class="side-pl" title={p.name} aria-current={nav.route === 'playlist' && nav.playlistId === p.id ? 'page' : undefined} onclick={() => nav.openPlaylist(p.id)}>
              <span class="side-pl-art"><Thumb src={p.thumbnail} seed={`playlist:${p.id}`} size={40} fill rounded="r-sm" /></span>
              <span class="side-pl-text"><span class="side-pl-name" dir="auto">{p.name}</span><span class="side-pl-sub nums">{p.trackCount} {p.trackCount === 1 ? 'song' : 'songs'}</span></span>
            </button>
          </li>
        {/each}
      </ul>
    </div>
    <button class="rail-item rail-settings" title="Settings" onclick={() => (nav.themeSheetOpen = true)}>
      <span class="rail-icon"><Icon name="settings" size={20} /></span><span class="rail-label">Settings</span>
    </button>
  </nav>
{:else}
  <nav class="bar-nav" aria-label="Main" data-layout="bar">
    {#each DESTINATIONS as it (it.route)}
      <button class="bar-item" data-toss-dest={it.route === 'queue' ? '' : undefined} aria-current={nav.route === it.route ? 'page' : undefined} onclick={() => nav.go(it.route)}>
        <span class="bar-pill"><Icon name={it.icon} size={22} /></span>{it.label}
      </button>
    {/each}
  </nav>
{/if}
