import { afterEach, describe, expect, it } from 'vitest';
import { selection, type SelectList } from './selection.svelte';

const song = (k: string) => ({ key: k, track: { key: `yt:${k}`, title: k, artist: 'A', durationMs: null, thumbnail: null } });
const listOf = (id: string, keys: string[]): SelectList => ({ id, label: id, rows: () => keys.map(song) });
const click = (mods: Partial<MouseEvent> = {}) => ({ ctrlKey: false, metaKey: false, shiftKey: false, ...mods }) as MouseEvent;

afterEach(() => selection.clear());

describe('selecting songs of a list', () => {
  const list = listOf('a', ['1', '2', '3', '4', '5']);

  it('starts with Ctrl or Cmd and a click; then a plain click adds or takes away a row', () => {
    expect(selection.click(list, '2', click())).toBe(false);
    expect(selection.click(list, '2', click({ ctrlKey: true }))).toBe(true);
    expect(selection.click(list, '4', click())).toBe(true);
    expect(selection.rows.map((r) => r.key)).toEqual(['2', '4']);
    selection.click(list, '2', click({ metaKey: true }));
    expect(selection.rows.map((r) => r.key)).toEqual(['4']);
    // Taking away the last row ends the selection: a click plays again.
    selection.click(list, '4', click());
    expect(selection.activeIn(list)).toBe(false);
    expect(selection.click(list, '4', click())).toBe(false);
  });

  it('Shift takes in the rows from the last one picked, in either direction, keeping the others', () => {
    selection.toggle(list, '4');
    selection.click(list, '2', click({ shiftKey: true }));
    expect(selection.rows.map((r) => r.key)).toEqual(['2', '3', '4']);
    selection.toggle(list, '1');
    selection.extend(list, '1');
    expect(selection.count).toBe(4);
  });

  it('holds the rows in the order of the list, not the order picked, and Ctrl+A takes them all', () => {
    selection.toggle(list, '5');
    selection.toggle(list, '1');
    expect(selection.tracks.map((t) => t.title)).toEqual(['1', '5']);
    selection.all(list);
    expect(selection.count).toBe(5);
  });

  it('belongs to one list: picking in another starts over there', () => {
    const other = listOf('b', ['1', '9']);
    selection.toggle(list, '1');
    selection.toggle(other, '9');
    expect(selection.activeIn(list)).toBe(false);
    expect(selection.has(other, '9')).toBe(true);
    expect(selection.has(other, '1')).toBe(false);
  });

  it('forgets rows that left the list', () => {
    const keys = ['1', '2', '3'];
    const live: SelectList = { id: 'c', label: 'c', rows: () => keys.map(song) };
    selection.all(live);
    keys.splice(1, 1);
    expect(selection.rows.map((r) => r.key)).toEqual(['1', '3']);
  });
});
