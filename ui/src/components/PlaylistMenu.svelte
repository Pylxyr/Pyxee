<script lang="ts">
  import { tick } from 'svelte';
  import { layers } from '$lib/layers.svelte';
  import { nav } from '$lib/nav.svelte';
  import { placePopup } from '$lib/popup';
  import { deletePlaylist, playPlaylist, renamePlaylist } from '$lib/actions';
  import Icon from './Icon.svelte';
  import MenuItem from './MenuItem.svelte';
  import Sheet from './Sheet.svelte';
  import Thumb from './Thumb.svelte';

  // The menu of one of the person's playlists (a right-click or the "More" button on its tile in Library or in the
  // sidebar): a pop-up beside the pointer in a wide window with a mouse, the in-page sheet elsewhere. Never a native menu.
  const p = $derived(nav.playlistMenu);
  const popup = $derived(p !== null && p.at !== null);
  const close = () => (nav.playlistMenu = null);
  /** Closes the menu, then acts on the playlist (captured first: the menu's playlist is gone once it closes). */
  function run(act: (id: number, name: string) => void) {
    const it = nav.playlistMenu;
    if (!it) return;
    close();
    act(it.id, it.name);
  }

  $effect(() => {
    if (popup) return layers.push(close);
  });

  let menu = $state<HTMLElement>();
  // Focus goes into the pop-up and back to what opened it, as a sheet does.
  $effect(() => {
    if (!popup) return;
    const opener = nav.playlistMenu?.opener;
    const restore = opener?.isConnected ? opener : null;
    void tick().then(() => menu?.querySelector<HTMLElement>('[role="menuitem"]:not(:disabled)')?.focus({ preventScroll: true }));
    return () => restore?.focus({ preventScroll: true });
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' || e.key === 'Tab') {
      e.preventDefault();
      e.stopPropagation();
      close();
      return;
    }
    const items = [...(menu?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)') ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    const to = e.key === 'ArrowDown' ? at + 1 : e.key === 'ArrowUp' ? at - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : null;
    if (to === null || items.length === 0) return;
    e.preventDefault();
    items[(to + items.length) % items.length]?.focus();
  }

  const songs = (n: number) => `${n} ${n === 1 ? 'song' : 'songs'}`;
</script>

{#if popup && p?.at}
  <div class="ctx-scrim" role="presentation" data-testid="playlist-menu-scrim" onpointerdown={close} oncontextmenu={(e) => { e.preventDefault(); close(); }}></div>
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div bind:this={menu} class="ctx popover bg-solid-2" role="menu" aria-label={p.name} data-testid="playlist-menu" {onkeydown} use:placePopup={p.at}>
    <div class="ctx-head" role="presentation">
      <Thumb src={p.thumbnail} seed={`pl:${p.id}`} size={36} rounded="r-sm" />
      <span class="min-w-0 flex-1">
        <span class="trow-title block" dir="auto">{p.name}</span>
        <span class="trow-artist block nums">{songs(p.trackCount)}</span>
      </span>
    </div>
    <!-- An empty playlist has nothing to play. -->
    {#if p.trackCount > 0}
      <button class="ctx-item" role="menuitem" onclick={() => run((id) => void playPlaylist(id, false))}><Icon name="play" size={16} fill /><span>Play</span></button>
      <button class="ctx-item" role="menuitem" onclick={() => run((id) => void playPlaylist(id, true))}><Icon name="shuffle" size={16} /><span>Shuffle</span></button>
      <div class="ctx-sep" role="separator"></div>
    {/if}
    <button class="ctx-item" role="menuitem" onclick={() => run(renamePlaylist)}><span class="ctx-gap"></span><span>Rename</span></button>
    <button class="ctx-item" role="menuitem" data-danger="" onclick={() => run((id, name) => void deletePlaylist(id, name))}><Icon name="trash" size={16} /><span>Delete playlist</span></button>
  </div>
{:else}
  <Sheet open={p !== null} title={p?.name ?? ''} returnFocus={p?.opener ?? null} onclose={close}>
    {#if p}
      {#if p.trackCount > 0}
        <MenuItem onclick={() => run((id) => void playPlaylist(id, false))}>Play</MenuItem>
        <MenuItem onclick={() => run((id) => void playPlaylist(id, true))}>Shuffle</MenuItem>
      {/if}
      <MenuItem onclick={() => run(renamePlaylist)}>Rename</MenuItem>
      <MenuItem onclick={() => run((id, name) => void deletePlaylist(id, name))}>Delete playlist</MenuItem>
    {/if}
  </Sheet>
{/if}
