import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { layers } from './layers.svelte';
import { nav, pageMove } from './nav.svelte';
import { backTarget, pageFrame, PAGE_SCALE, PAGE_SHIFT_PX, systemBack, watchSystemBack, BACK_EVENT } from './systemback.svelte';
import { follow, swipeOutcome, SWIPE_COMMIT, SWIPE_FLICK } from './swipe';
import { recedeFrames, RECEDE_DIM, RECEDE_SCALE } from './sheet';
import { feel, initHaptics } from './haptics';
import { platform } from './platform.svelte';

describe('layers', () => {
  it('close from the top, and one that closed by itself is not closed again', () => {
    const closed: string[] = [];
    const offA = layers.push(() => closed.push('a'));
    const offB = layers.push(() => closed.push('b'));
    expect(layers.depth).toBe(2);
    offB(); // b closed on its own (Escape, its button)
    expect(layers.closeTop()).toBe(true);
    expect(closed).toEqual(['a']);
    offA();
    expect(layers.depth).toBe(0);
    expect(layers.closeTop()).toBe(false);
  });
});

describe('page moves', () => {
  it('fade between places, push what is opened, pop on Back', () => {
    expect(pageMove('home', 'library', 'open')).toBe('place');
    expect(pageMove('library', 'home', 'back')).toBe('place');
    expect(pageMove('home', 'artist', 'open')).toBe('push');
    expect(pageMove('artist', 'playlist', 'open')).toBe('push');
    expect(pageMove('playlist', 'artist', 'back')).toBe('pop');
    expect(pageMove('artist', 'home', 'back')).toBe('pop');
    expect(pageMove('home', 'artist', 'forward')).toBe('push');
  });
});

describe('system Back', () => {
  beforeEach(() => {
    while (layers.depth) layers.closeTop();
  });

  it('goes for what is open first, then the page before, then Home; nothing from Home', () => {
    nav.go('home');
    expect(backTarget()).toBeNull();
    const off = layers.push(() => {});
    expect(backTarget()).toBe('layer');
    off();
    nav.go('library');
    expect(backTarget()).toBe('home'); // not every place visited before
    nav.openArtist('Someone');
    expect(backTarget()).toBe('page');
    systemBack.handle({ phase: 'back', progress: 1, edge: 'none' });
    expect(nav.route).toBe('library');
    systemBack.handle({ phase: 'back', progress: 1, edge: 'none' });
    expect(nav.route).toBe('home');
    expect(backTarget()).toBeNull();
  });

  it('closes the layer on top when let go, and a cancelled gesture closes nothing', () => {
    let closed = 0;
    const off = layers.push(() => {
      closed++;
      off();
    });
    systemBack.handle({ phase: 'start', progress: 0, edge: 'left' });
    systemBack.handle({ phase: 'progress', progress: 0.6, edge: 'left' });
    systemBack.handle({ phase: 'cancel', progress: 0, edge: 'left' });
    expect(closed).toBe(0);
    systemBack.handle({ phase: 'back', progress: 1, edge: 'none' }); // the 3-button bar: no gesture before it
    expect(closed).toBe(1);
    expect(layers.depth).toBe(0);
  });

  it('previews the page toward the edge the swipe came from, shrinking it', () => {
    expect(pageFrame(1, 'left').transform).toBe(`translateX(${PAGE_SHIFT_PX.toFixed(2)}px) scale(${(1 - PAGE_SCALE).toFixed(4)})`);
    expect(pageFrame(1, 'right').transform).toBe(`translateX(${(-PAGE_SHIFT_PX).toFixed(2)}px) scale(${(1 - PAGE_SCALE).toFixed(4)})`);
    expect(pageFrame(0, 'left').transform).toBe('translateX(0.00px) scale(1.0000)');
    expect(pageFrame(4, 'left')).toEqual(pageFrame(1, 'left')); // clamped
  });

  it('tells the system whether it wants Back, and only when that changes', async () => {
    const calls: boolean[] = [];
    const stop = watchSystemBack({ setBackEnabled: async (on) => void calls.push(on) });
    flushSync();
    const first = calls.length;
    const off = layers.push(() => {});
    flushSync();
    off();
    flushSync();
    expect(calls.slice(first)).toEqual(backTarget() === null ? [true, false] : []);
    let closed = false;
    const off2 = layers.push(() => {
      closed = true;
      off2();
    });
    window.dispatchEvent(new CustomEvent(BACK_EVENT, { detail: { phase: 'back', progress: 1, edge: 'none' } }));
    expect(closed).toBe(true);
    stop();
  });

  it('asks again after the system could not be told', async () => {
    const calls: boolean[] = [];
    let fail = true;
    const stop = watchSystemBack({
      setBackEnabled: (on) => {
        calls.push(on);
        return fail ? Promise.reject(new Error('no plugin')) : Promise.resolve();
      },
    });
    flushSync();
    await Promise.resolve();
    fail = false;
    const off = layers.push(() => {});
    flushSync();
    expect(calls.at(-1)).toBe(true);
    off();
    stop();
  });
});

describe('swipe to skip', () => {
  const W = 300;
  it('changes the song past a third of the bar, either way', () => {
    expect(swipeOutcome(-W * SWIPE_COMMIT, 0, W)).toBe('next');
    expect(swipeOutcome(W * SWIPE_COMMIT, 0, W)).toBe('previous');
    expect(swipeOutcome(-W * SWIPE_COMMIT + 1, 0, W)).toBeNull();
  });
  it('a quick flick is enough, but not one against the drag or a twitch', () => {
    expect(swipeOutcome(-40, -SWIPE_FLICK, W)).toBe('next');
    expect(swipeOutcome(-40, SWIPE_FLICK, W)).toBeNull(); // flicked back
    expect(swipeOutcome(-10, -2000, W)).toBeNull(); // too short
  });
  it('gives way less and less past the free part, never leaving under the finger', () => {
    expect(follow(50, W)).toBe(50);
    expect(follow(-W, W)).toBeGreaterThan(-W);
    expect(follow(-W, W)).toBeLessThan(-W * 0.45);
  });
});

describe('the page behind Now Playing', () => {
  it('steps back as the sheet comes up and is untouched when it is down', () => {
    expect(recedeFrames(0)).toEqual({ shell: { transform: 'scale(1.0000)', borderRadius: '0.0px' }, scrim: { opacity: '0.000' } });
    expect(recedeFrames(1).shell.transform).toBe(`scale(${(1 - RECEDE_SCALE).toFixed(4)})`);
    expect(recedeFrames(1).scrim.opacity).toBe(RECEDE_DIM.toFixed(3));
    expect(recedeFrames(2)).toEqual(recedeFrames(1));
  });
});

describe('haptics', () => {
  const was = platform.os;
  afterEach(() => {
    platform.os = was;
  });
  it('are asked for on a phone only, and a failure is quiet', async () => {
    const haptic = vi.fn(() => Promise.reject(new Error('no motor')));
    initHaptics({ haptic });
    platform.os = 'windows';
    feel('confirm');
    expect(haptic).not.toHaveBeenCalled();
    platform.os = 'android';
    feel('confirm');
    expect(haptic).toHaveBeenCalledWith('confirm');
    await Promise.resolve();
  });
});

describe('layers in effects', () => {
  it('a component that adds itself while open does not run its effect again because of it', () => {
    let runs = 0;
    let open = $state(true);
    const stop = $effect.root(() => {
      $effect(() => {
        runs++;
        if (open) return layers.push(() => (open = false));
      });
    });
    flushSync();
    expect(runs).toBe(1);
    expect(layers.depth).toBe(1);
    layers.closeTop();
    flushSync();
    expect(layers.depth).toBe(0);
    expect(runs).toBe(2);
    stop();
  });
});
