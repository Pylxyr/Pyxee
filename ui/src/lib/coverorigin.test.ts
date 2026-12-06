import { afterEach, describe, expect, it, vi } from 'vitest';
import { coverUnder, noteCoverOrigin, takeCoverOrigin, watchCoverOrigin } from './coverorigin';

function page(html: string) {
  document.body.innerHTML = html;
  for (const el of document.querySelectorAll<HTMLElement>('[data-cover]')) {
    el.getBoundingClientRect = () => ({ width: 40, height: 40, top: 100, left: 10, bottom: 140, right: 50 }) as DOMRect;
  }
}
afterEach(() => {
  document.body.innerHTML = '';
  noteCoverOrigin(null);
  vi.restoreAllMocks();
});

describe('coverUnder', () => {
  it('finds the cover inside the control that was pressed', () => {
    page('<ul><li><button id="play"><span data-cover></span><b id="t">Title</b></button><button id="more">...</button></li></ul>');
    expect(coverUnder(document.getElementById('t'))).toBe(document.querySelector('[data-cover]'));
    expect(coverUnder(document.getElementById('play'))).toBe(document.querySelector('[data-cover]'));
  });

  it('is nothing for a control without a cover, a press on the bar, or no element', () => {
    page('<ul><li><button id="more">...</button></li></ul><div class="dock"><button id="b"><span data-cover></span></button></div><section data-np-sheet><button id="n"><span data-cover></span></button></section>');
    expect(coverUnder(document.getElementById('more'))).toBeNull();
    expect(coverUnder(document.getElementById('b'))).toBeNull();
    expect(coverUnder(document.getElementById('n'))).toBeNull();
    expect(coverUnder(null)).toBeNull();
    expect(coverUnder(document)).toBeNull();
  });
});

describe('takeCoverOrigin', () => {
  it('hands the pressed cover over once, only while it is fresh, in the page and on screen', () => {
    page('<button id="p"><span data-cover></span></button>');
    const cover = document.querySelector<HTMLElement>('[data-cover]')!;
    expect(takeCoverOrigin()).toBeNull(); // nothing pressed

    noteCoverOrigin(cover);
    expect(takeCoverOrigin()).toBe(cover);
    expect(takeCoverOrigin()).toBeNull(); // taken: the next song has none

    noteCoverOrigin(cover);
    vi.spyOn(performance, 'now').mockReturnValue(performance.now() + 3000);
    expect(takeCoverOrigin()).toBeNull(); // a press long ago is not why this song started
  });

  it('is null for a cover that was removed, scrolled off screen, hidden, or is under an inert page', () => {
    page('<button><span data-cover></span></button>');
    const cover = document.querySelector<HTMLElement>('[data-cover]')!;
    cover.getBoundingClientRect = () => ({ width: 40, height: 40, top: 5000, left: 10, bottom: 5040, right: 50 }) as DOMRect;
    noteCoverOrigin(cover);
    expect(takeCoverOrigin()).toBeNull();
    cover.getBoundingClientRect = () => ({ width: 0, height: 0, top: 0, left: 0, bottom: 0, right: 0 }) as DOMRect;
    noteCoverOrigin(cover);
    expect(takeCoverOrigin()).toBeNull();
    page('<div inert><button><span data-cover></span></button></div>');
    noteCoverOrigin(document.querySelector<HTMLElement>('[data-cover]'));
    expect(takeCoverOrigin()).toBeNull();
    page('<button><span data-cover></span></button>');
    const gone = document.querySelector<HTMLElement>('[data-cover]')!;
    noteCoverOrigin(gone);
    gone.remove();
    expect(takeCoverOrigin()).toBeNull();
  });

  it('remembers what a press landed on, and forgets it when the next press is on something else', () => {
    watchCoverOrigin();
    watchCoverOrigin(); // idempotent
    page('<button id="a"><span data-cover></span></button><button id="b">Pause</button>');
    document.getElementById('a')!.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    expect(takeCoverOrigin()).toBe(document.querySelector('[data-cover]'));
    document.getElementById('a')!.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    document.getElementById('b')!.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    expect(takeCoverOrigin()).toBeNull();
  });
});
