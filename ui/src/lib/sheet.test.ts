import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { tick } from 'svelte';
import { dismissByDrag, DRAG_START_PX, openByDrag, settle, sheetClock } from './sheet';
import { nav } from './nav.svelte';
import { EMPTY_STATE, player } from './player.svelte';
import { DEMO_TRACKS } from './mock';

const H = 800;
let now = 0;
let bar: HTMLElement;
let sheet: HTMLElement | null;
const cleanup: Array<() => void> = [];

function ptr(target: EventTarget, type: string, x: number, y: number, extra: PointerEventInit = {}) {
  now += 16;
  target.dispatchEvent(new PointerEvent(type, { pointerId: 1, isPrimary: true, button: 0, clientX: x, clientY: y, bubbles: true, cancelable: true, ...extra }));
}
/** A hand: press, then move through `ys` 16 ms apart (so the speed is exactly what the steps say), then release. */
async function drag(target: Element, x: number, ys: number[], opts: { release?: boolean; wait?: number } = {}) {
  ptr(target, 'pointerdown', x, ys[0]!);
  for (const y of ys.slice(1)) {
    ptr(window, 'pointermove', x, y);
    await tick();
  }
  now += opts.wait ?? 0;
  if (opts.release !== false) ptr(window, 'pointerup', x, ys.at(-1)!);
  for (let i = 0; i < 6; i++) await tick();
}
/** Mounts what Now Playing's root is to the gesture (the real component is not needed to test the physics). */
function mountSheet() {
  sheet = document.createElement('div');
  sheet.setAttribute('data-np-sheet', '');
  sheet.getBoundingClientRect = () => ({ height: H, top: 0, bottom: H, width: 400, left: 0, right: 400, x: 0, y: 0, toJSON() {} }) as DOMRect;
  const grab = document.createElement('div');
  grab.setAttribute('data-sheet-grab', '');
  sheet.append(grab);
  const slider = document.createElement('input');
  slider.type = 'range';
  sheet.append(slider);
  document.body.append(sheet);
  return { grab, slider };
}

beforeEach(() => {
  now = 1000;
  sheetClock.now = () => now;
  player.state = { ...EMPTY_STATE, seq: 1, queue: [{ id: 1, track: DEMO_TRACKS[0]!, origin: { kind: 'user' } as never }], audible: 1, current: 1 };
  Object.assign(nav, { nowPlayingOpen: false, npCovering: false, morphing: false, sheetBusy: false });
  bar = document.createElement('div');
  const label = document.createElement('span');
  bar.append(label);
  document.body.append(bar);
  Object.defineProperty(window, 'innerHeight', { value: H, configurable: true });
});
afterEach(() => {
  cleanup.splice(0).forEach((f) => f());
  document.body.innerHTML = '';
  sheet = null;
  player.state = EMPTY_STATE;
  Object.assign(nav, { nowPlayingOpen: false, npCovering: false, morphing: false, sheetBusy: false });
});

describe('pulling the bar up', () => {
  const setup = () => {
    cleanup.push(openByDrag(bar).destroy);
    // The page renders Now Playing once `nowPlayingOpen` is true: the sheet exists by the next tick.
    const begin = nav.beginSheet.bind(nav);
    nav.beginSheet = (from) => {
      begin(from);
      if (from === 'closed') mountSheet();
    };
    cleanup.push(() => delete (nav as { beginSheet?: unknown }).beginSheet);
  };

  it('leaves a press that hardly moves alone: it is a click', async () => {
    setup();
    await drag(bar.firstElementChild!, 100, [700, 700 - (DRAG_START_PX - 1)]);
    expect(nav.nowPlayingOpen).toBe(false);
    expect(nav.sheetBusy).toBe(false);
  });

  it('follows the hand, and lets go open when it is past the middle', async () => {
    setup();
    await drag(bar.firstElementChild!, 100, [760, 700, 600, 500, 400, 300], { release: false });
    expect(nav.sheetBusy).toBe(true);
    expect(nav.nowPlayingOpen).toBe(true);
    expect(nav.npCovering).toBe(false); // the page behind is still showing under the rising sheet
    expect(sheet!.style.transform).toBe(`translateY(${H - 460}px)`); // 760 -> 300: 460 px up
    ptr(window, 'pointerup', 100, 300);
    for (let i = 0; i < 6; i++) await tick();
    expect(nav.nowPlayingOpen).toBe(true);
    expect(nav.npCovering).toBe(true);
    expect(nav.sheetBusy).toBe(false);
    expect(nav.morphing).toBe(false);
    expect(sheet!.style.transform).toBe(''); // handed back to the layout
  });

  it('lets go closed when it was only pulled a little, and takes Now Playing away again', async () => {
    setup();
    await drag(bar.firstElementChild!, 100, [760, 750, 745, 740]); // slow: 300 px/s at most
    expect(nav.nowPlayingOpen).toBe(false);
    expect(nav.sheetBusy).toBe(false);
    expect(nav.morphing).toBe(false);
  });

  it('a quick flick opens it from a short pull, a held pause does not', async () => {
    setup();
    await drag(bar.firstElementChild!, 100, [760, 690, 620, 550]); // 70 px per 16 ms
    expect(nav.nowPlayingOpen).toBe(true);
    nav.endSheet(false);
    sheet?.remove();
    sheet = null;
    await tick();
    await drag(bar.firstElementChild!, 100, [760, 690, 620, 550], { wait: 400 }); // the same pull, then still for a while
    expect(nav.nowPlayingOpen).toBe(false);
  });

  it('is cancelled by the system like a slow release: nothing is kept half-open', async () => {
    setup();
    await drag(bar.firstElementChild!, 100, [760, 700, 640], { release: false });
    ptr(window, 'pointercancel', 100, 640);
    for (let i = 0; i < 6; i++) await tick();
    expect(nav.sheetBusy).toBe(false);
    expect(nav.nowPlayingOpen).toBe(false);
  });

  it('ignores a sideways drag, a press on a slider, a secondary button, and an empty player', async () => {
    setup();
    ptr(bar.firstElementChild!, 'pointerdown', 100, 700);
    ptr(window, 'pointermove', 160, 695);
    ptr(window, 'pointermove', 170, 600);
    ptr(window, 'pointerup', 170, 600);
    expect(nav.nowPlayingOpen).toBe(false);

    const slider = document.createElement('input');
    slider.type = 'range';
    bar.append(slider);
    await drag(slider, 100, [700, 600, 500]);
    expect(nav.nowPlayingOpen).toBe(false);

    ptr(bar.firstElementChild!, 'pointerdown', 100, 700, { button: 2 });
    ptr(window, 'pointermove', 100, 500, { button: 2 });
    expect(nav.nowPlayingOpen).toBe(false);

    player.state = EMPTY_STATE;
    await drag(bar.firstElementChild!, 100, [700, 600, 500]);
    expect(nav.nowPlayingOpen).toBe(false);
  });

  it('drops the click a drag ends with, and passes an ordinary one', async () => {
    setup();
    let clicks = 0;
    bar.addEventListener('click', () => clicks++);
    await drag(bar.firstElementChild!, 100, [760, 700, 600, 500, 400, 300]);
    bar.firstElementChild!.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
    expect(clicks).toBe(0);
    await new Promise((r) => setTimeout(r, 120));
    bar.firstElementChild!.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
    expect(clicks).toBe(1);
  });

  it('does not start while a sheet is already moving', async () => {
    setup();
    nav.sheetBusy = true;
    await drag(bar.firstElementChild!, 100, [760, 600, 400]);
    expect(nav.nowPlayingOpen).toBe(false);
  });
});

describe('pulling Now Playing down', () => {
  beforeEach(() => {
    nav.nowPlayingOpen = true;
    nav.npCovering = true;
  });
  const setup = () => {
    const parts = mountSheet();
    cleanup.push(dismissByDrag(sheet!).destroy);
    return parts;
  };

  it('closes when pulled past the third of it, and shows the page while it is held', async () => {
    const { grab } = setup();
    await drag(grab, 100, [100, 160, 220, 280, 340], { release: false });
    expect(sheet!.style.transform).toBe('translateY(240px)');
    expect(nav.npCovering).toBe(false);
    ptr(window, 'pointerup', 100, 340);
    for (let i = 0; i < 6; i++) await tick();
    expect(nav.nowPlayingOpen).toBe(false);
    expect(nav.sheetBusy).toBe(false);
  });

  it('springs back when pulled less, covering the page again', async () => {
    const { grab } = setup();
    await drag(grab, 100, [100, 130, 160, 190], { wait: 300 });
    expect(nav.nowPlayingOpen).toBe(true);
    expect(nav.npCovering).toBe(true);
    expect(sheet!.style.transform).toBe('');
  });

  it('gives way a little when pulled up, never lifting off the screen', async () => {
    const { grab } = setup();
    await drag(grab, 100, [300, 260, 200], { release: false });
    // moving up first is not a close drag: nothing is held
    expect(nav.sheetBusy).toBe(false);
    expect(sheet!.style.transform).toBe('');
  });

  it('only takes hold of the marked top and cover, and leaves sliders to themselves', async () => {
    const { slider } = setup();
    await drag(slider, 100, [100, 200, 300]);
    expect(nav.nowPlayingOpen).toBe(true);
    await drag(sheet!, 100, [100, 200, 300]); // the sheet itself, not a grab area
    expect(nav.nowPlayingOpen).toBe(true);
  });
});

describe('settle', () => {
  it('rests exactly at the target when it cannot animate (no animate, reduced motion, a zero distance)', async () => {
    const el = document.createElement('div');
    await settle(el, 300, 0, -1500);
    expect(el.style.transform).toBe('translateY(0px)');
    await settle(el, 0, 800, 0);
    expect(el.style.transform).toBe('translateY(800px)');
    await settle(el, 800, 800.2, 0);
    expect(el.style.transform).toBe('translateY(800.2px)');
  });

  it('plays one spring animation carrying the release speed, then lets go of it', async () => {
    const el = document.createElement('div');
    let call: { frames: Keyframe[]; opts: KeyframeAnimationOptions } | null = null;
    let cancelled = false;
    (el as unknown as { animate: unknown }).animate = (frames: Keyframe[], opts: KeyframeAnimationOptions) => {
      call = { frames, opts };
      return { finished: Promise.resolve(), cancel: () => (cancelled = true) };
    };
    await settle(el, 600, 0, -2000);
    expect(call).not.toBeNull();
    expect(call!.frames).toEqual([{ transform: 'translateY(600px)' }, { transform: 'translateY(0px)' }]);
    expect(call!.opts.fill).toBe('forwards');
    expect(typeof call!.opts.duration).toBe('number');
    expect(el.style.transform).toBe('translateY(0px)');
    expect(cancelled).toBe(true);
  });
});
