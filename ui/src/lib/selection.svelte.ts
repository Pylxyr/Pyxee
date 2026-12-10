import type { TrackDto } from './bindings/TrackDto';

/**
 * Several songs of one list chosen at once, to play, queue, like or add to a playlist together (a playlist's own songs
 * can also be removed together). A selection belongs to one list: picking a row of another list starts over there.
 *
 * How a selection starts: Ctrl (Cmd on a Mac) or Shift and a click on a row, or Select in a song's menu (the way on a
 * touch screen and from the keyboard). While a list has a selection, a click on one of its rows adds or takes away that
 * row instead of playing it, Shift and a click takes in every row from the last one picked, and Ctrl+A takes them all.
 * Escape, the bar's Close button or leaving the page ends it.
 */

/** A row of a list as a selection holds it: its key in the list (a song can be in a list twice) and its song. */
export interface SelectRow {
  key: string;
  track: TrackDto;
  /** The row's id in its own list (a playlist entry), for what the list itself does with it. */
  entryId?: number;
}

/** What a list adds to the selection bar (a playlist: Remove from playlist). */
export interface SelectAction {
  label: string;
  icon: string;
  danger?: boolean;
  run: (rows: SelectRow[]) => void | Promise<void>;
}

/** A list whose rows can be selected. `rows` reads its rows as they are now, in their order. */
export interface SelectList {
  id: string;
  label: string;
  rows: () => SelectRow[];
  actions?: SelectAction[];
}

/** The context key under which a list hands its `SelectList` to its rows. */
export const SELECT_LIST = Symbol('select-list');

let lists = 0;
/** A new id for a list, unique while the app runs. */
export const newListId = (): string => `list-${++lists}`;

class Selection {
  list = $state<SelectList | null>(null);
  #keys = $state<string[]>([]);
  #anchor: string | null = null;

  /** The selected rows still in their list, in the list's order. */
  get rows(): SelectRow[] {
    const list = this.list;
    if (!list) return [];
    const keys = new Set(this.#keys);
    return list.rows().filter((r) => keys.has(r.key));
  }
  get count(): number {
    return this.rows.length;
  }
  get tracks(): TrackDto[] {
    return this.rows.map((r) => r.track);
  }

  /** Whether `list` has a selection (its rows then select instead of playing). */
  activeIn(list: SelectList | null | undefined): boolean {
    return !!list && this.list?.id === list.id && this.#keys.length > 0;
  }
  has(list: SelectList | null | undefined, key: string): boolean {
    return this.activeIn(list) && this.#keys.includes(key);
  }

  /** Adds the row, or takes it away when it is selected already; the selection ends with its last row. */
  toggle(list: SelectList, key: string) {
    this.#use(list);
    this.#keys = this.#keys.includes(key) ? this.#keys.filter((k) => k !== key) : [...this.#keys, key];
    this.#anchor = key;
    if (this.#keys.length === 0) this.clear();
  }

  /** Takes in every row from the last one picked to this one (Shift and a click). */
  extend(list: SelectList, key: string) {
    this.#use(list);
    const order = list.rows().map((r) => r.key);
    const from = this.#anchor === null ? -1 : order.indexOf(this.#anchor);
    const to = order.indexOf(key);
    if (from < 0 || to < 0) return this.toggle(list, key);
    const span = order.slice(Math.min(from, to), Math.max(from, to) + 1);
    this.#keys = [...new Set([...this.#keys, ...span])];
  }

  /** Every row of the list (Ctrl+A). */
  all(list: SelectList) {
    this.#use(list);
    this.#keys = list.rows().map((r) => r.key);
  }

  clear() {
    this.list = null;
    this.#keys = [];
    this.#anchor = null;
  }

  /**
   * What a click on a row does while a selection may be going: true when it selected (and must not play). With Ctrl or
   * Cmd it adds or takes away the row, with Shift it takes in the rows from the last one picked; with neither, it only
   * selects in a list that has a selection.
   */
  click(list: SelectList | null | undefined, key: string, e: MouseEvent | KeyboardEvent): boolean {
    if (!list) return false;
    if (e.shiftKey) this.extend(list, key);
    else if (e.ctrlKey || e.metaKey || this.activeIn(list)) this.toggle(list, key);
    else return false;
    return true;
  }

  #use(list: SelectList) {
    if (this.list?.id !== list.id) {
      this.#keys = [];
      this.#anchor = null;
    }
    this.list = list;
  }
}

export const selection = new Selection();
