import { describe, expect, it } from 'vitest';
import { linearEasing, rubber, settleOpen, SHEET_SPRING, simulateSpring, Velocity } from './spring';

describe('simulateSpring', () => {
  it('starts at 0 and ends at exactly 1, settled well inside the cap', () => {
    const r = simulateSpring(SHEET_SPRING, 0);
    expect(r.samples[0]).toBe(0);
    expect(r.samples.at(-1)).toBe(1);
    expect(r.duration).toBeGreaterThan(100);
    expect(r.duration).toBeLessThan(1200);
  });

  it('overshoots a little for a flick and not at all for a critically damped spring', () => {
    const flick = simulateSpring(SHEET_SPRING, 6);
    const peak = Math.max(...flick.samples);
    expect(peak).toBeGreaterThan(1.005);
    expect(peak).toBeLessThan(1.15);
    const critical = simulateSpring({ stiffness: 340, damping: 2 * Math.sqrt(340) }, 0);
    expect(Math.max(...critical.samples)).toBeLessThanOrEqual(1.0001);
  });

  it('a faster release arrives sooner', () => {
    const slow = simulateSpring(SHEET_SPRING, 0);
    const fast = simulateSpring({ stiffness: 340, damping: 2 * Math.sqrt(340) }, 8);
    const at = (r: ReturnType<typeof simulateSpring>) => r.samples.findIndex((s) => s > 0.5);
    expect(at(fast)).toBeLessThan(at(slow));
  });

  it('a release moving the wrong way first gives way, then comes back', () => {
    const r = simulateSpring(SHEET_SPRING, -12, 1);
    expect(Math.min(...r.samples)).toBeLessThan(-0.01);
    expect(r.samples.at(-1)).toBe(1);
  });

  it('survives nonsense: NaN speed, and a spring that never settles is cut at the cap', () => {
    expect(simulateSpring(SHEET_SPRING, Number.NaN).samples.at(-1)).toBe(1);
    const ringing = simulateSpring({ stiffness: 340, damping: 0 }, 0);
    expect(ringing.duration).toBeLessThanOrEqual(1216);
  });

  it('is a linear() easing with every sample', () => {
    const r = simulateSpring(SHEET_SPRING, 0);
    const css = linearEasing(r);
    expect(css.startsWith('linear(0, ')).toBe(true);
    expect(css.endsWith(', 1)')).toBe(true);
    expect(css.split(',').length).toBe(r.samples.length);
  });
});

describe('Velocity', () => {
  it('reads the recent speed, signed, in px/s', () => {
    const v = new Velocity();
    for (let i = 0; i <= 5; i++) v.push(i * 16, i * 8); // 8 px per 16 ms = 500 px/s down
    expect(v.perSecond(80)).toBeCloseTo(500, 0);
    const up = new Velocity();
    for (let i = 0; i <= 5; i++) up.push(i * 16, -i * 16);
    expect(up.perSecond(80)).toBeCloseTo(-1000, 0);
  });

  it('is 0 for too few moves, or a pointer that stopped before it was released', () => {
    const v = new Velocity();
    expect(v.perSecond(0)).toBe(0);
    v.push(0, 0);
    expect(v.perSecond(10)).toBe(0);
    v.push(16, 40);
    v.push(32, 80);
    expect(v.perSecond(40)).toBeGreaterThan(0);
    expect(v.perSecond(400)).toBe(0); // held still for a while
  });

  it('forgets old moves, so a slow start does not drag a flick down', () => {
    const v = new Velocity();
    for (let i = 0; i < 20; i++) v.push(i * 16, i); // slow
    for (let i = 1; i <= 4; i++) v.push(320 + i * 16, 20 + i * 20); // then fast
    expect(v.perSecond(384)).toBeGreaterThan(1000);
  });
});

describe('rubber and settleOpen', () => {
  it('rubber gives way less and less, never past the limit', () => {
    expect(rubber(0, 100)).toBe(0);
    expect(rubber(-5, 100)).toBe(0);
    expect(rubber(50, 100)).toBeLessThan(50);
    expect(rubber(50, 100)).toBeGreaterThan(0);
    expect(rubber(10_000, 100)).toBeLessThan(100);
    expect(rubber(400, 100) - rubber(200, 100)).toBeLessThan(rubber(200, 100) - rubber(0, 100));
  });

  it('settleOpen: the middle decides, a flick overrules it', () => {
    expect(settleOpen(100, 0, 800)).toBe(true); // a quarter down from open
    expect(settleOpen(500, 0, 800)).toBe(false);
    expect(settleOpen(500, -2000, 800)).toBe(true); // flicked up from low down
    expect(settleOpen(100, 3000, 800)).toBe(false); // flicked down from near the top
    expect(settleOpen(0, 0, 0)).toBe(true);
    // a flick goes the way it was thrown, even from the wrong side of the middle
    expect(settleOpen(790, -950, 800)).toBe(true);
    expect(settleOpen(10, 950, 800)).toBe(false);
    expect(settleOpen(500, -400, 800)).toBe(false); // too slow to be a flick: 500 - 72 is still past the middle
  });
});
