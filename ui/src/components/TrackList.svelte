<script lang="ts">
  import WindowRows from '../components/WindowRows.svelte';
  import type { Snippet } from 'svelte';
  import type { TrackDto } from '$lib/bindings/TrackDto';
  import type { MenuExtra } from '$lib/nav.svelte';
  import { withKeys } from '$lib/keys';
  import { setContext, untrack } from 'svelte';
  import { SELECT_LIST, newListId, type SelectList, type SelectRow } from '$lib/selection.svelte';
  import TrackRow from './TrackRow.svelte';

  /**
   * A list of songs as a table. Give it `tracks` and `onplay` for the usual rows, or put your own rows in as children
   * (Search mixes songs with artists and playlists). `head` draws the column names above the first row.
   *
   * Its songs can be selected together (`selection.svelte.ts`): the usual rows always; your own rows when `select` lists
   * them (each row then names its `selectKey`).
   */
  let { label, tracks, onplay, numbered = true, head = true, sleeves = false, extras, select, selectable: canSelect = true, children }: {
    label: string;
    /** Lines the rows' song menu adds at its end (Home's Recently played: Remove from Recently played). */
    extras?: (t: TrackDto) => MenuExtra[];
    tracks?: TrackDto[];
    onplay?: (index: number) => void;
    numbered?: boolean;
    /** Size thumbnails to their actual tile on the recent record shelf. */
    sleeves?: boolean;
    head?: boolean;
    /** The rows of your own children that can be selected, in their order. */
    select?: SelectRow[];
    /** False where the selection bar cannot be seen (a list inside Now Playing). */
    selectable?: boolean;
    children?: Snippet;
  } = $props();
  // Keyed by the song (and its occurrence), not by its place: a row keeps its cover when the rows before it change.
  const rows = $derived(tracks ? withKeys(tracks, (t) => t.key) : []);
  const selectable: SelectList = {
    id: newListId(),
    get label() {
      return label;
    },
    rows: () => select ?? rows.map((r) => ({ key: r.key, track: r.item })),
  };
  // Whether its rows can be selected is settled when the list is made.
  if (untrack(() => canSelect)) setContext(SELECT_LIST, selectable);
</script>

<div class="tracklist">
  {#if head}
    <div class="tracklist-head" aria-hidden="true">
      <span>#</span><span>Title</span><span class="col-artist">Artist</span><span class="col-time">Time</span>
    </div>
  {/if}
  <ul aria-label={label}>
    {#if tracks}
      <WindowRows {rows}>{#snippet children(r)}
        <TrackRow {sleeves} track={r.item} selectKey={r.key} index={numbered ? r.index : undefined} extras={extras?.(r.item)} onplay={() => onplay?.(r.index)} />
      {/snippet}</WindowRows>
    {/if}
    {@render children?.()}
  </ul>
</div>
