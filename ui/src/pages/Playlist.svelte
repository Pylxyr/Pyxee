<script lang="ts">
  import { songs, titleOf } from '$lib/format';
  import { deletePlaylist } from '$lib/actions';
  import { playlistList } from '$lib/offline.svelte';
  import OfflineKeep from '../components/OfflineKeep.svelte';
  import OfflineStatus from '../components/OfflineStatus.svelte';
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { player } from '$lib/player.svelte';
  import { snackbar } from '$lib/snackbar.svelte';
  import { messageOf } from '$lib/backend';
  import { Loaded } from '$lib/loaded.svelte';
  import { reorder } from '$lib/reorder';
  import { focusNeighbour } from '$lib/focus';
  import { markListChange } from '$lib/motion';
  import { flipList } from '$lib/flip';
  import { popupMenus } from '$lib/menu';
  import type { PopupPoint } from '$lib/popup';
  import { SORTS, sortedEntryIds, type PlaylistSort } from '$lib/playlist-sort';
  import type { PlaylistDto } from '$lib/bindings/PlaylistDto';
  import { setContext } from 'svelte';
  import { SELECT_LIST, newListId, type SelectList, type SelectRow } from '$lib/selection.svelte';
  import Button from '../components/Button.svelte';
  import ContextMenu from '../components/ContextMenu.svelte';
  import MenuItem from '../components/MenuItem.svelte';
  import Sheet from '../components/Sheet.svelte';
  import EditableRow from '../components/EditableRow.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import Icon from '../components/Icon.svelte';
  import IconButton from '../components/IconButton.svelte';
  import PageHeader from '../components/PageHeader.svelte';
  import ScrollPage from '../components/ScrollPage.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import Sleeve from '../components/Sleeve.svelte';
  import Spine from '../components/Spine.svelte';
  import { usePageTint } from '$lib/pagetint.svelte';

  // The playlist loads on its own (`Loaded`): "not there" is shown only when the backend says it is gone, a failed read
  // keeps what is on screen, and opening another playlist starts from a clean slate.
  const source = new Loaded<PlaylistDto>();
  const pl = $derived(source.data);
  // The page takes its tint from the first song's cover (the playlist's own picture).
  usePageTint(() => pl?.entries[0]?.track.thumbnail ?? null);
  /** The row being dragged and where it would land (null when nothing is being dragged). */
  let drag = $state<{ id: number; from: number; to: number } | null>(null);
  let listEl = $state<HTMLElement>();
  const rows = () => [...(listEl?.querySelectorAll<HTMLElement>('[data-row]') ?? [])];
  let shownId: number | null = null;

  $effect(() => {
    void library.revision;
    const id = nav.playlistId;
    const b = library.backend;
    if (id == null || !b) return;
    if (shownId !== id) {
      shownId = id;
      source.reset();
    }
    void source.load(() => b.playlistGet(id));
  });

  const tracks = $derived(pl?.entries.map((e) => e.track) ?? []);

  /** The Play and Shuffle buttons: the whole playlist, in order or shuffled. A row plays from its song and leaves shuffle alone. */
  function play(shuffle: boolean) {
    if (tracks.length === 0) return;
    if (shuffle !== player.state.shuffle) player.toggleShuffle();
    player.playTracks(tracks);
  }

  function rename() {
    const p = pl;
    if (!p) return;
    nav.namePrompt = {
      title: 'Rename playlist',
      initial: p.name,
      confirm: 'Save',
      run: (name) => library.backend!.playlistRename(p.id, name).catch((e) => Promise.reject(messageOf(e))),
    };
  }

  /** Saves the playlist as a file; the system's own dialog asks where, and closing it saves nothing. */
  async function exportFile() {
    if (!pl) return;
    try {
      const note = await library.backend!.playlistExport(pl.id);
      if (note) snackbar.push(note);
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  function remove() {
    if (pl) void deletePlaylist(pl.id, pl.name);
  }

  async function removeEntry(entryId: number, title: string, from: Element | null) {
    markListChange();
    focusNeighbour(from);
    try {
      const removed = await library.backend!.playlistRemoveEntry(entryId);
      snackbar.push(`Removed "${title}"`, { action: { label: 'Undo', run: () => void library.backend!.playlistRestoreEntry(removed) } });
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  /** Takes the selected songs out of the playlist together; one Undo puts them all back in their places. */
  async function removeSelected(rows: SelectRow[]) {
    const ids = rows.flatMap((r) => (r.entryId === undefined ? [] : [r.entryId]));
    if (ids.length === 0) return;
    markListChange();
    const b = library.backend!;
    const removed = await b.playlistRemoveEntries(ids);
    snackbar.push(`Removed ${songs(removed.length)}`, { action: { label: 'Undo', run: () => void b.playlistRestoreEntries(removed).catch((e) => snackbar.push(messageOf(e))) } });
  }

  // The songs can be selected together: the bar then offers to remove them too.
  const selectable: SelectList = {
    id: newListId(),
    get label() {
      return pl ? `Songs in ${pl.name}` : 'Songs';
    },
    rows: () => (pl?.entries ?? []).map((e) => ({ key: String(e.entryId), track: e.track, entryId: e.entryId })),
    actions: [{ label: 'Remove from playlist', icon: 'trash', danger: true, run: removeSelected }],
  };
  setContext(SELECT_LIST, selectable);

  function move(entryId: number, to: number) {
    if (!pl || to < 0 || to >= pl.entries.length) return;
    library.backend!.playlistMoveEntry(entryId, to).catch((e) => snackbar.push(messageOf(e)));
  }

  /** Sort: a pop-up under the button in a wide window with a mouse, the in-page sheet elsewhere. */
  let sortMenu = $state<{ at: PopupPoint | null; opener: HTMLElement } | null>(null);
  function openSort(ev: MouseEvent) {
    const button = ev.currentTarget as HTMLElement;
    const r = button.getBoundingClientRect();
    sortMenu = { at: popupMenus() ? { x: r.right, y: r.bottom + 4, align: 'end' } : null, opener: button };
  }

  /** Puts the playlist in that order for good (it is the playlist's order from then on), with Undo. */
  async function sortBy(by: PlaylistSort) {
    sortMenu = null;
    const p = pl;
    const sort = SORTS.find((x) => x.by === by)!;
    if (!p) return;
    const ids = sortedEntryIds(p.entries, by);
    if (ids.every((id, i) => id === p.entries[i]?.entryId)) return void snackbar.push(`Already sorted ${sort.done}`);
    const b = library.backend!;
    try {
      const before = await b.playlistSetOrder(p.id, ids);
      snackbar.push(`Sorted ${sort.done}`, { action: { label: 'Undo', run: () => void b.playlistSetOrder(p.id, before).catch((e) => snackbar.push(messageOf(e))) } });
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  const overOf = (id: number, i: number): 'above' | 'below' | null =>
    drag && drag.to === i && drag.id !== id ? (drag.to < drag.from ? 'above' : 'below') : null;
</script>

<ScrollPage>
  {#snippet header()}
    {#if pl}
      <PageHeader title={pl.name} meta={songs(pl.entries.length)}>
        {#snippet lead()}
          <Sleeve src={pl?.entries[0]?.track.thumbnail ?? null} seed={`pl:${pl?.id}`} />
        {/snippet}
        {#snippet actions()}
          <Button variant="primary" disabled={tracks.length === 0} onclick={() => play(false)}>Play</Button>
          <Button disabled={tracks.length === 0} onclick={() => play(true)}>Shuffle</Button>
          <Button disabled={tracks.length < 2} aria-haspopup="menu" aria-expanded={sortMenu !== null} onclick={openSort} data-testid="playlist-sort">Sort</Button>
          <OfflineKeep list={playlistList(pl.id)} name={pl.name} />
          <Button onclick={rename}>Rename</Button>
          <Button disabled={tracks.length === 0} onclick={exportFile}>Export</Button>
          <Button onclick={remove}>Delete</Button>
        {/snippet}
      </PageHeader>
    {:else if !source.missing}
      <PageHeader title="Playlist" />
    {/if}
  {/snippet}

  {#if source.missing}
    <EmptyState icon="library" title="This playlist no longer exists" text="It may have been deleted. Your other playlists are in the Library." />
  {:else if !pl && source.error}
    <div class="notice" role="alert">
      <p class="t-strong">The playlist could not be opened.</p>
      <p class="muted mt-1">{source.error}</p>
      <Button class="mt-3" variant="primary" onclick={() => nav.playlistId != null && library.backend && void source.load(() => library.backend!.playlistGet(nav.playlistId!))}>Try again</Button>
    </div>
  {:else if !pl}
    <Skeleton rows={8} />
  {:else}
    {#if source.error}<p class="accent-text mb-3" role="alert">Couldn't refresh this playlist: {source.error}</p>{/if}
    <OfflineStatus class="mb-3" list={playlistList(pl.id)} />
    {#if pl.entries.length === 0}
      <EmptyState icon="music" title="This playlist is empty" text="Choose Add to playlist on any song to put it here." />
    {:else}
      {@const list = pl}
      <Spine {tracks} onplay={(i) => player.playTracks(tracks, i)} />
      <ul aria-label="Songs in {list.name}" bind:this={listEl} use:flipList>
        {#each list.entries as e, i (e.entryId)}
          <EditableRow
            data-row
            track={e.track}
            selectKey={String(e.entryId)}
            index={i}
            over={overOf(e.entryId, i)}
            dragging={drag?.id === e.entryId}
            onplay={() => player.playTracks(tracks, i)}
          >
            {#snippet handle()}
              <span
                class="handle"
                role="presentation"
                title="Drag to reorder"
                data-testid="drag-handle"
                use:reorder={{
                  index: i,
                  rows,
                  onover: (to) => (drag = to === null ? null : { id: e.entryId, from: i, to }),
                  ondrop: (to) => move(e.entryId, to),
                }}><Icon name="drag" size={18} /></span>
            {/snippet}
            {#snippet actions()}
              <IconButton icon="up" iconSize={18} label="Move {titleOf(e.track)} up" disabled={i === 0} onclick={() => move(e.entryId, i - 1)} />
              <IconButton icon="down" iconSize={18} label="Move {titleOf(e.track)} down" disabled={i === list.entries.length - 1} onclick={() => move(e.entryId, i + 1)} />
              <IconButton icon="close" iconSize={18} label="Remove {titleOf(e.track)} from playlist" onclick={(ev) => removeEntry(e.entryId, titleOf(e.track), ev.currentTarget)} />
            {/snippet}
          </EditableRow>
        {/each}
      </ul>
    {/if}
  {/if}
</ScrollPage>

{#if sortMenu?.at}
  <ContextMenu at={sortMenu.at} label="Sort by" opener={sortMenu.opener} onclose={() => (sortMenu = null)} testid="sort-menu">
    {#each SORTS as s (s.by)}
      <button class="ctx-item" role="menuitem" onclick={() => void sortBy(s.by)}><span class="ctx-gap"></span><span>{s.label}</span></button>
    {/each}
  </ContextMenu>
{:else}
  <Sheet open={sortMenu !== null} title="Sort by" returnFocus={sortMenu?.opener ?? null} onclose={() => (sortMenu = null)}>
    {#each SORTS as s (s.by)}
      <MenuItem onclick={() => void sortBy(s.by)}>{s.label}</MenuItem>
    {/each}
  </Sheet>
{/if}
