import { describe, expect, it } from 'vitest';
import { contrast, mixHex, paletteFromArt, paletteFromRoles, readableOn, type CoverRoles } from './color';
import { luminanceOfTone, toneChromaHue, toneColor, toneOfLuminance, warmedHue } from './tonal';

describe('tones', () => {
  it('are CIE L*: the luminance of a tone is the same for every hue and chroma', () => {
    for (const tone of [6, 17, 34, 50, 76, 89.5, 97]) {
      for (let hue = 0; hue < 360; hue += 15) {
        for (const chroma of [0, 0.03, 0.12, 0.3]) {
          const got = toneChromaHue(toneColor(hue, chroma, tone)).tone;
          // Rounding to 8 bits moves a dark colour a little further than a light one.
          expect(Math.abs(got - tone), `hue ${hue} chroma ${chroma} tone ${tone} gave ${got}`).toBeLessThan(0.8);
        }
      }
    }
  });

  it('run from black to white and invert', () => {
    expect(toneColor(40, 0.1, 0)).toBe('#000000');
    expect(toneColor(40, 0.1, 100)).toBe('#ffffff');
    for (const t of [2, 8, 30, 70, 99]) expect(toneOfLuminance(luminanceOfTone(t))).toBeCloseTo(t, 2);
  });

  it('turn a dark yellow toward amber and leave everything else where it was', () => {
    expect(warmedHue(100, 85)).toBe(100);
    expect(warmedHue(100, 30)).toBeLessThan(78);
    expect(warmedHue(30, 30)).toBe(30);
    expect(warmedHue(140, 30)).toBe(140);
    expect(warmedHue(260, 6)).toBe(260);
  });
});

describe('a theme from any colour at all', () => {
  // Every corner of what a cover can hand over: each hue, from nearly grey to as vivid as a screen goes, dark to light.
  const colours: string[] = [];
  for (let hue = 0; hue < 360; hue += 12) {
    for (const chroma of [0, 0.015, 0.05, 0.15, 0.32]) for (const tone of [4, 35, 60, 90, 99]) colours.push(toneColor(hue, chroma, tone));
  }

  const failures = (roles: CoverRoles | null, art: string, scheme: 'dark' | 'light') => {
    const p = roles ? paletteFromRoles(roles, scheme) : { colors: paletteFromArt(art, scheme), accent2: null, accent3: null };
    const c = p.colors;
    const out: string[] = [];
    const need = (what: string, a: string, b: string, min: number) => {
      if (contrast(a, b) < min) out.push(`${art} ${scheme} ${what}: ${a} on ${b} ${contrast(a, b).toFixed(2)} < ${min}`);
    };
    const row = mixHex(c.surface2, c.accent, 0.16);
    for (const g of [c.bg, c.surface, c.surface2]) {
      need('text', c.fg, g, 4.5);
      need('secondary text', c.muted, g, 4.5);
      need('accent', c.accent, g, 3);
    }
    const ink = mixHex(c.fg, c.accent, 0.75);
    for (const g of [c.bg, c.surface, row]) need('accent text', ink, g, 4.5);
    need('accent on the chosen row', c.accent, row, 3);
    need('text on the accent', readableOn(c.accent), c.accent, 4.5);
    if (p.accent2 && p.accent3) {
      for (const x of [p.accent2, p.accent3]) {
        for (const g of [c.bg, c.surface, c.surface2]) need('second colours', x, g, 3);
        need('text on a second colour', readableOn(x), x, 4.5);
      }
      for (let i = 0; i <= 8; i++) need('text on the gradient', readableOn(c.accent), mixHex(c.accent, p.accent2, i / 8), 4.5);
    }
    return out;
  };

  it('reads, with one colour', () => {
    const bad = colours.flatMap((art) => (['dark', 'light'] as const).flatMap((s) => failures(null, art, s)));
    expect(bad.slice(0, 12)).toEqual([]);
  });

  it('reads, with three colours taken from anywhere', () => {
    const bad: string[] = [];
    for (let i = 0; i < colours.length; i++) {
      const roles: CoverRoles = {
        primary: colours[i]!, secondary: colours[(i * 7 + 3) % colours.length]!, tertiary: colours[(i * 13 + 11) % colours.length]!,
        dark: null, light: null, hued: true, colourShare: (i % 10) / 10,
      };
      for (const s of ['dark', 'light'] as const) bad.push(...failures(roles, colours[i]!, s));
    }
    expect(bad.slice(0, 12)).toEqual([]);
  });
});
