import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import Seek from './Seek.svelte';
import { EMPTY_STATE, player } from '$lib/player.svelte';
import { seekMode } from '$lib/seekmode.svelte';
import { pixelPct } from '$lib/seekbar';

const DUR = 200_000;
const W = 420;

function show(transport: 'playing' | 'paused', positionMs: number) {
  player.state = {
    ...EMPTY_STATE,
    seq: 1,
    transport: transport === 'playing' ? { state: 'playing', id: 1 } : { state: 'paused', id: 1, loaded: true },
    audible: 1,
    current: 1,
    positionMs,
  };
}
const pctOf = (c: HTMLElement) => c.querySelector<HTMLInputElement>('input')!.style.getPropertyValue('--pct');
const mount = () => render(Seek, { positionMs: player.positionMs, durationMs: DUR, onseek: () => {} });
const posNow = () => player.estimatedPositionMs();

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} unobserve() {} });
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockReturnValue({ width: W, height: 20, x: 0, y: 0, top: 0, left: 0, right: W, bottom: 20, toJSON() {} });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  seekMode.value = 'step';
  player.state = EMPTY_STATE;
});

describe('seek bar, pixel mode', () => {
  beforeEach(() => (seekMode.value = 'pixel'));

  it('moves the fill by one pixel at a time, between the once-a-second reports', async () => {
    show('playing', 10_000);
    const { container } = mount();
    flushSync();
    expect(parseFloat(pctOf(container))).toBeCloseTo(pixelPct(10_000, DUR, W), 6);
    const seen = new Set<string>();
    for (let i = 0; i < 10; i++) {
      await vi.advanceTimersByTimeAsync(100); // 1 s with no report: 2 pixel boundaries (at 476 and 952 ms)
      flushSync();
      seen.add(pctOf(container));
      expect(parseFloat(pctOf(container))).toBeCloseTo(pixelPct(posNow(), DUR, W), 6);
    }
    // one pixel is 100/420 %; the fill took 2 steps in 1 s, each exactly one pixel
    expect(seen.size).toBe(3);
  });

  it('arms nothing while paused, and nothing once the reports have stopped', async () => {
    show('paused', 10_000);
    mount();
    flushSync();
    expect(vi.getTimerCount()).toBe(0);
    show('playing', 10_000);
    flushSync();
    expect(vi.getTimerCount()).toBe(1);
    await vi.advanceTimersByTimeAsync(5_000); // no report: the clock is capped, then the timers stop
    expect(vi.getTimerCount()).toBe(0);
  });

  it('keeps the time label and the slider value at the reported second', async () => {
    show('playing', 10_000);
    const { container } = mount();
    await vi.advanceTimersByTimeAsync(900);
    flushSync();
    expect(container.querySelector('input')!.getAttribute('aria-valuetext')).toBe('0:10 of 3:20');
  });
});

describe('seek bar, glide and steps modes', () => {
  let calls: { frames: Keyframe[]; opts: KeyframeAnimationOptions; startedAt: number; cancel: ReturnType<typeof vi.fn>; pause: ReturnType<typeof vi.fn> }[];
  beforeEach(() => {
    calls = [];
    Element.prototype.animate = function (frames: Keyframe[], opts: KeyframeAnimationOptions) {
      const startedAt = Date.now();
      const a = {
        playState: 'running',
        get currentTime() {
          return Date.now() - startedAt;
        },
        cancel: vi.fn(() => (a.playState = 'idle')),
        pause: vi.fn(() => (a.playState = 'paused')),
      };
      calls.push({ frames, opts, startedAt, cancel: a.cancel, pause: a.pause });
      return a as unknown as Animation;
    } as never;
  });
  afterEach(() => delete (Element.prototype as { animate?: unknown }).animate);
  const fill = (c: HTMLElement) => c.querySelector<HTMLElement>('.seek-fill')!;

  it('starts one animation for the rest of the song and leaves it running across reports', async () => {
    seekMode.value = 'glide';
    show('playing', 10_000);
    const { container } = mount();
    flushSync();
    expect(calls).toHaveLength(1);
    expect(calls[0]!.opts.duration).toBe(DUR - 10_000);
    expect(calls[0]!.opts.easing).toBe('steps(399, jump-end)'); // one step per device pixel still to fill (95% of 420)
    expect(calls[0]!.frames).toEqual([{ transform: 'scaleX(0.05)' }, { transform: 'scaleX(1)' }]);
    for (let s = 1; s <= 5; s++) {
      await vi.advanceTimersByTimeAsync(1_000);
      show('playing', 10_000 + s * 1_000); // on time: the clock and the animation agree
      flushSync();
    }
    expect(calls).toHaveLength(1);
    expect(calls[0]!.cancel).not.toHaveBeenCalled();
    expect(fill(container)).toBeTruthy();
    expect(pctOf(container)).toBe('0%'); // the native track's own fill is off
  });

  it('starts again on a seek and on a drift over 300 ms, not on a small one', async () => {
    seekMode.value = 'glide';
    show('playing', 10_000);
    mount();
    flushSync();
    await vi.advanceTimersByTimeAsync(1_000);
    show('playing', 11_250); // 250 ms ahead of the animation: left alone
    flushSync();
    expect(calls).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1_000);
    show('playing', 12_000 + 1_000 + 400); // 400 ms off: restart
    flushSync();
    expect(calls).toHaveLength(2);
    expect(calls[0]!.cancel).toHaveBeenCalled();
    show('playing', 90_000); // a seek
    flushSync();
    expect(calls).toHaveLength(3);
    expect(calls[2]!.opts.duration).toBe(DUR - 90_000);
  });

  it('stops on pause (a still bar, no animation) and when the reports stop', async () => {
    seekMode.value = 'glide';
    show('playing', 10_000);
    const { container } = mount();
    flushSync();
    show('paused', 10_000);
    flushSync();
    expect(calls[0]!.cancel).toHaveBeenCalled();
    expect(fill(container).style.transform).toBe('scaleX(0.05)');
    show('playing', 20_000);
    flushSync();
    expect(calls).toHaveLength(2);
    await vi.advanceTimersByTimeAsync(2_000); // no report for 2 s
    expect(calls[1]!.pause).toHaveBeenCalled();
  });

  it('divides the rest of the song into a few steps a second in steps mode', () => {
    seekMode.value = 'steps';
    show('playing', 10_000);
    mount();
    flushSync();
    expect(calls[0]!.opts.easing).toBe('steps(399, jump-end)'); // 190 s x 4 a second = 760, capped to the 399 px still to fill
  });
});

describe('seek bar, keyboard and release', () => {
  it('arrow keys step 5 s, Shift 10 s, and repeated presses add up before the player reports', async () => {
    const { fireEvent } = await import('@testing-library/svelte');
    const seen: number[] = [];
    show('paused', 60_000);
    const { container } = render(Seek, { positionMs: 60_000, durationMs: DUR, onseek: (ms: number) => seen.push(ms) });
    const input = container.querySelector('input')!;
    await fireEvent.keyDown(input, { key: 'ArrowRight' });
    await fireEvent.keyDown(input, { key: 'ArrowRight' });
    await fireEvent.keyDown(input, { key: 'ArrowLeft', shiftKey: true });
    expect(seen).toEqual([65_000, 70_000, 60_000]);
  });

  it('after a release the thumb stays at the target until the position reaches it', async () => {
    const { fireEvent } = await import('@testing-library/svelte');
    show('paused', 10_000);
    const { container, rerender } = render(Seek, { positionMs: 10_000, durationMs: DUR, onseek: () => {} });
    const input = container.querySelector<HTMLInputElement>('input')!;
    await fireEvent.input(input, { target: { value: '150000' } });
    await fireEvent.change(input, { target: { value: '150000' } });
    expect(input.valueAsNumber).toBe(150_000); // not snapped back to 10 s
    await rerender({ positionMs: 150_500, durationMs: DUR, onseek: () => {} });
    expect(input.valueAsNumber).toBe(150_500); // the report arrived: the thumb follows the player again
  });

  it('letting go seeks even when the browser sends no change (let go where it was pressed), and only once', async () => {
    const { fireEvent } = await import('@testing-library/svelte');
    show('playing', 0);
    const seen: number[] = [];
    const { container, rerender } = render(Seek, { positionMs: 0, durationMs: DUR, onseek: (ms: number) => seen.push(ms) });
    const input = container.querySelector<HTMLInputElement>('input')!;
    // Pressed at 0:00, dragged away and back to 0:00: the browser fires input events, then no change.
    await fireEvent.input(input, { target: { value: '30000' } });
    await fireEvent.input(input, { target: { value: '0' } });
    await fireEvent.pointerUp(input);
    expect(seen).toEqual([0]);
    // The song plays on: the bar follows it instead of staying held at 0:00.
    await rerender({ positionMs: 5_000, durationMs: DUR, onseek: (ms: number) => seen.push(ms) });
    vi.advanceTimersByTime(3100);
    await Promise.resolve();
    expect(input.valueAsNumber).toBe(5_000);
    // A drag that ends with both a pointer up and a change seeks once.
    await fireEvent.input(input, { target: { value: '90000' } });
    await fireEvent.pointerUp(input);
    await fireEvent.change(input, { target: { value: '90000' } });
    expect(seen).toEqual([0, 90_000]);
  });

  it('lets go after a while when the position never arrives (a failed seek)', async () => {
    const { fireEvent } = await import('@testing-library/svelte');
    show('paused', 10_000);
    const { container } = render(Seek, { positionMs: 10_000, durationMs: DUR, onseek: () => {} });
    const input = container.querySelector<HTMLInputElement>('input')!;
    await fireEvent.change(input, { target: { value: '150000' } });
    vi.advanceTimersByTime(3100);
    await Promise.resolve();
    expect(input.valueAsNumber).toBe(10_000);
  });
});

describe('seek bar, waveform', () => {
  const shape = Array.from({ length: 160 }, (_, i) => (i * 37) % 256);
  const host = (c: HTMLElement) => c.querySelector<HTMLElement>('.seek-host')!;

  it('draws the shape as a mask on the bar, in each way the bar can move', () => {
    for (const mode of ['step', 'pixel', 'glide'] as const) {
      seekMode.value = mode;
      const { container, unmount } = render(Seek, { positionMs: 0, durationMs: DUR, onseek: () => {}, shape });
      expect(host(container).classList.contains('waved')).toBe(true);
      expect(host(container).style.getPropertyValue('--wave')).toContain('data:image/svg+xml');
      expect(container.querySelector('input')!.getAttribute('aria-label')).toBe('Seek'); // still one slider
      unmount();
    }
  });

  it('stays the plain line without a shape, with a useless one, or while the length is unknown', () => {
    for (const props of [{ shape: null }, { shape: [] as number[] }, { shape: new Array(160).fill(0) }]) {
      const { container, unmount } = render(Seek, { positionMs: 0, durationMs: DUR, onseek: () => {}, ...props });
      expect(host(container).classList.contains('waved')).toBe(false);
      unmount();
    }
    const { container } = render(Seek, { positionMs: 0, durationMs: null, onseek: () => {}, shape });
    expect(container.querySelector('.seek-host')).toBeNull();
    expect(container.querySelector('[role="progressbar"]')).not.toBeNull();
  });
});
