import { describe, expect, it } from 'vitest';
import { barHeight, MIN_BINS, waveMask, waveSvg } from './waveform';

describe('waveform', () => {
  it('draws one bar per stretch, taller for louder ones, never below the stub', () => {
    const bins = [0, 64, 128, 192, 255, 255, 128, 0];
    const svg = waveSvg(bins)!;
    expect(svg).toContain("viewBox='0 0 8 32'");
    expect(svg.match(/M/g)).toHaveLength(8);
    expect(barHeight(0)).toBeGreaterThan(0);
    expect(barHeight(255)).toBe(32);
    expect(barHeight(64)).toBeLessThan(barHeight(192));
    // clamps what the backend should never send
    expect(barHeight(-5)).toBe(barHeight(0));
    expect(barHeight(900)).toBe(32);
  });

  it('draws nothing for an empty, too short or silent shape', () => {
    expect(waveSvg(null)).toBeNull();
    expect(waveSvg(undefined)).toBeNull();
    expect(waveSvg([])).toBeNull();
    expect(waveSvg(new Array(MIN_BINS - 1).fill(200))).toBeNull();
    expect(waveSvg(new Array(160).fill(0))).toBeNull();
    expect(waveMask([])).toBeNull();
  });

  it('is a url() that is safe inside a style attribute', () => {
    const mask = waveMask(new Array(160).fill(180))!;
    expect(mask.startsWith('url("data:image/svg+xml,')).toBe(true);
    expect(mask.endsWith('")')).toBe(true);
    const body = mask.slice('url("data:image/svg+xml,'.length, -2);
    expect(body).not.toMatch(/[<>#"]/);
    expect(mask.length).toBeLessThan(8000);
  });
});
