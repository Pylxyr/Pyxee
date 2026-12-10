<script lang="ts">
  import { songs } from '$lib/format';
  import { selection } from '$lib/selection.svelte';
  import { library } from '$lib/library.svelte';
  import { nav } from '$lib/nav.svelte';
  import { messageOf } from '$lib/backend';
  import { snackbar } from '$lib/snackbar.svelte';
  import Icon from './Icon.svelte';
  import MenuItem from './MenuItem.svelte';
  import Sheet from './Sheet.svelte';
  import Thumb from './Thumb.svelte';
  import type { TrackDto } from '$lib/bindings/TrackDto';

  const tracks = $derived(nav.pickTracks);
  // Several songs (a selection) are named in the title; the selection ends once they are added.
  const title = $derived(tracks && tracks.length > 1 ? `Add ${songs(tracks.length)} to a playlist` : 'Add to playlist');

  function take(): TrackDto[] | null {
    const t = tracks;
    nav.pickTracks = null;
    if (t && t.length > 1) selection.clear();
    return t && t.length > 0 ? t : null;
  }

  async function add(p: { id: number; name: string }) {
    const t = take();
    if (t) await library.addToPlaylist(p, t);
  }

  function create() {
    const t = take();
    if (!t) return;
    nav.namePrompt = {
      title: 'New playlist',
      initial: '',
      confirm: 'Create',
      run: async (name) => {
        const id = await library.backend!.playlistCreate(name, t).catch((e) => Promise.reject(messageOf(e)));
        snackbar.push(t.length > 1 ? `Added ${songs(t.length)} to ${name.trim()}` : `Added to ${name.trim()}`, { action: { label: 'Open', run: () => nav.openPlaylist(id) } });
      },
    };
  }
</script>

<Sheet open={tracks !== null} {title} onclose={() => (nav.pickTracks = null)}>
  <MenuItem onclick={create}>
    <span class="flex h-10 w-10 items-center justify-center r-sm bg-surface-2"><Icon name="plus" size={18} /></span>
    New playlist…
  </MenuItem>
  <ul class="max-h-72 overflow-y-auto">
    {#each library.playlists as p (p.id)}
      <li>
        <MenuItem onclick={() => add(p)}>
          <Thumb src={p.thumbnail} seed={`pl:${p.id}`} size={40} rounded="r-sm" />
          <span class="min-w-0 flex-1">
            <span class="trow-title block">{p.name}</span>
            <span class="trow-artist block">{songs(p.trackCount)}</span>
          </span>
        </MenuItem>
      </li>
    {/each}
  </ul>
</Sheet>
