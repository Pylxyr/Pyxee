import { describe, expect, it } from 'vitest';
import { parted, particles, scattered } from './veil';

describe('spoiler veil particles', () => {
  it('fills the area evenly enough, the same field for the same seed, capped', () => {
    const a = particles('entry-7', 300, 56);
    expect(a.length).toBe(Math.round((300 * 56) / 40));
    expect(particles('entry-7', 300, 56)).toEqual(a);
    expect(particles('entry-8', 300, 56)).not.toEqual(a);
    expect(a.every((d) => d.x >= 0 && d.x < 300 && d.y >= 0 && d.y < 56)).toBe(true);
    expect(particles('big', 4000, 4000).length).toBe(1200);
  });

  it('parts around the pointer and leaves the rest alone', () => {
    const d = { x: 110, y: 100, r: 1, a: 1 };
    const near = parted(d, { x: 100, y: 100 });
    expect(near.x).toBeGreaterThan(110);
    expect(near.y).toBe(100);
    expect(parted(d, { x: 300, y: 100 })).toEqual(d);
    expect(parted(d, null)).toEqual(d);
  });

  it('scatters outward and is gone at the end of the reveal', () => {
    const d = { x: 50, y: 10, r: 1, a: 0.8 };
    const mid = scattered(d, { x: 10, y: 10 }, 0.5);
    expect(mid.x).toBeGreaterThan(50);
    expect(mid.a).toBeCloseTo(0.4);
    expect(scattered(d, { x: 10, y: 10 }, 1).a).toBe(0);
  });
});
