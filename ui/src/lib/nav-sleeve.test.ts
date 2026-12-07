import { afterEach, describe, expect, it, vi } from 'vitest';
import { nav } from './nav.svelte';
import { noteCoverOrigin } from './coverorigin';

const doc = document as unknown as { startViewTransition?: unknown };

afterEach(() => {
  delete doc.startViewTransition;
  document.body.innerHTML = '';
  nav.route = 'home';
  nav.release = null;
});

describe('opening a release from a cover', () => {
  it('names the pressed cover for the flight, then hands the name to the new sleeve once it is drawn', async () => {
    const from = document.createElement('span');
    from.getBoundingClientRect = () => ({ x: 10, y: 10, width: 100, height: 100, top: 10, left: 10, right: 110, bottom: 110, toJSON: () => ({}) });
    document.body.append(from);
    noteCoverOrigin(from);
    const names: string[] = [];
    let finish!: () => void;
    doc.startViewTransition = vi.fn((update: () => Promise<void>) => {
      names.push(from.style.getPropertyValue('view-transition-name'));
      // The new page draws its sleeve during the update.
      const sleeve = document.createElement('div');
      sleeve.setAttribute('data-sleeve', '');
      sleeve.innerHTML = '<span class="sleeve-cover"></span>';
      document.body.append(sleeve);
      const done = update();
      const finished = new Promise<void>((r) => (finish = r));
      return { ready: done, updateCallbackDone: done, finished };
    });
    nav.openRelease({ id: 'OLAK1', title: 'First Album', subtitle: 'Album', thumbnail: null, artist: 'Demo Artist' });
    expect(names).toEqual(['sleeve']); // the old cover carried the name into the snapshot
    await vi.waitFor(() => expect(nav.route).toBe('release'));
    const cover = document.querySelector<HTMLElement>('.sleeve-cover')!;
    await vi.waitFor(() => expect(cover.style.getPropertyValue('view-transition-name')).toBe('sleeve'));
    expect(from.style.getPropertyValue('view-transition-name')).toBe('');
    finish();
    await vi.waitFor(() => expect(cover.style.getPropertyValue('view-transition-name')).toBe(''));
  });

  it('just slides when no cover was pressed', () => {
    const start = vi.fn((update: () => Promise<void>) => {
      const done = update();
      return { ready: done, updateCallbackDone: done, finished: done };
    });
    doc.startViewTransition = start;
    nav.openRelease({ id: 'OLAK2', title: 'Other', subtitle: '', thumbnail: null, artist: '' });
    expect(start).toHaveBeenCalledTimes(1);
    expect(document.querySelector('[style*="sleeve"]')).toBeNull();
  });
});
