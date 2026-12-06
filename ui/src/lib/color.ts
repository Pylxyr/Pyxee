import type { Scheme, ThemeColors } from './themes';
import { isKnownMissing, isMissingStill, noteMissing, thumbCandidates } from './thumb';
import { hexFromOklab, toneChromaHue, toneColor, toOklab, type Oklch } from './tonal';

/** The colours a cover is known by: its main one, one that sets itself apart from it, and sometimes a third. */
export interface CoverColors {
  a: string;
  b: string;
  /** A third colour of its own, when the cover has one (a card's looks make one up from `a` otherwise). */
  c?: string;
}

/** A colour of the picture and how much of the picture it covers (0-1), grey, black and white included. */
interface Swatch {
  hex: string;
  share: number;
  h: number;
  s: number;
  l: number;
}

/** What the picture is made of, by how much of it each colour covers, largest first. */
function swatches(data: Uint8ClampedArray): Swatch[] {
  const found = new Map<number, { n: number; r: number; g: number; b: number }>();
  let total = 0;
  for (let i = 0; i + 3 < data.length; i += 4) {
    if (data[i + 3]! < 128) continue;
    const r = data[i]!, g = data[i + 1]!, b = data[i + 2]!;
    const key = ((r >> 5) << 6) | ((g >> 5) << 3) | (b >> 5);
    const e = found.get(key) ?? { n: 0, r: 0, g: 0, b: 0 };
    e.n++; e.r += r; e.g += g; e.b += b;
    found.set(key, e);
    total++;
  }
  return [...found.values()]
    .sort((x, y) => y.n - x.n)
    .map((e) => {
      const hex = toHex(e.r / e.n, e.g / e.n, e.b / e.n);
      const [h, s, l] = toHsl(hex);
      return { hex, share: e.n / total, h, s, l };
    });
}

/**
 * Below this OKLCH chroma a pixel is grey for our purposes: the faint warm or cool cast of a grey sleeve is below it.
 * Dark colours have less chroma for the same look (a dark navy is "bluish" at a third of it), so it scales with lightness.
 */
const minChroma = (L: number) => 0.04 * clamp(L / 0.7, 0.5, 1);
/**
 * A cover needs this much colour (the chroma of its coloured pixels, summed and divided by the number of pixels) before
 * it gets a hue; less and its theme is neutral. Measured on real covers: grey, black and white sleeves with a cast are
 * below 0.004, a black cover with a 6 % red logo is 0.011, the palest coloured cover measured was 0.025.
 */
const MIN_COLOUR = 0.008;
/** A hue must cover this much of the picture to count as a colour of the cover. */
const MIN_HUE_SHARE = 0.04;
const HUE_BINS = 36;

/** A hue the cover really has: its colour, how much of the picture it covers, and where it sits on the wheel. */
interface Hue {
  hex: string;
  share: number;
  h: number;
}

/**
 * The hues of a picture, strongest first (up to three, each at least 45 degrees from the one before), if the picture has
 * enough colour at all, and how much of the picture is coloured (0-1). Every pixel with some chroma and a lightness a theme can use votes for its hue with
 * the size of its chroma, so a broad area of a muted colour does not lose to a speck of a vivid one, and a faint cast over
 * grey does not count at all. A hue's colour is the chroma-weighted mean of the pixels around it.
 */
function hues(data: Uint8ClampedArray): { found: Hue[]; meanL: number; share: number } {
  type Bin = { mass: number; n: number; l: number; a: number; b: number };
  const bins: Bin[] = Array.from({ length: HUE_BINS }, () => ({ mass: 0, n: 0, l: 0, a: 0, b: 0 }));
  let total = 0, colour = 0, lSum = 0, lN = 0, voters = 0;
  for (let i = 0; i + 3 < data.length; i += 4) {
    if (data[i + 3]! < 128) continue;
    total++;
    const [L, a, b] = toOklab(data[i]!, data[i + 1]!, data[i + 2]!);
    if (L >= 0.15 && L <= 0.95) {
      lSum += L;
      lN++;
    }
    const c = Math.hypot(a, b);
    if (c < minChroma(L) || L < 0.08 || L > 0.96) continue;
    const bin = bins[Math.floor((((Math.atan2(b, a) * 180) / Math.PI + 360) % 360) / (360 / HUE_BINS)) % HUE_BINS]!;
    bin.mass += c; bin.n++; bin.l += L * c; bin.a += a * c; bin.b += b * c;
    colour += c;
    voters++;
  }
  const meanL = lN > 0 ? lSum / lN : 0.5;
  if (total === 0 || colour / total < MIN_COLOUR) return { found: [], meanL, share: 0 };
  const open = bins.map(() => true);
  const found: Hue[] = [];
  while (found.length < 3) {
    let best = -1, bestMass = 0;
    const window = (k: number) => {
      const w = { mass: 0, n: 0, l: 0, a: 0, b: 0 };
      for (let d = -2; d <= 2; d++) {
        const j = (k + d + HUE_BINS) % HUE_BINS;
        if (!open[j]) continue;
        const e = bins[j]!;
        w.mass += e.mass; w.n += e.n; w.l += e.l; w.a += e.a; w.b += e.b;
      }
      return w;
    };
    for (let k = 0; k < HUE_BINS; k++) {
      const w = window(k);
      if (w.mass > bestMass) { bestMass = w.mass; best = k; }
    }
    if (best < 0) break;
    const w = window(best);
    if (w.n / total < MIN_HUE_SHARE) break;
    // Every sum was weighted by the pixel's chroma, so the mean is too: the vivid pixels of the window set its colour.
    const a = w.a / w.mass, b = w.b / w.mass, L = w.l / w.mass;
    found.push({ hex: hexFromOklab(L, a, b), share: w.n / total, h: (best + 0.5) * (360 / HUE_BINS) });
    for (let d = -4; d <= 4; d++) open[(best + d + HUE_BINS) % HUE_BINS] = false;
  }
  return { found, meanL, share: voters / total };
}

/**
 * The cover's main colour, and a second one that is really in the picture: another hue, or the dark that sits beside it
 * (a yellow sleeve with black type gives yellow and near-black). Only a cover with one colour and nothing else makes
 * the second one up, as the same colour a little darker: a hue turned around the wheel is a colour the cover never had
 * (yellow turned a step is green). A third colour is given when the cover has a third hue.
 *
 * A grey, black or white cover (or one with only a faint cast, or a speck of colour) has no hue: its main colour is a
 * grey, so its theme is neutral. A hue taken from a few stray pixels would turn it pink or red.
 */
export function dominantPair(data: Uint8ClampedArray): CoverColors | null {
  const { found, meanL } = hues(data);
  let total = 0;
  for (let i = 3; i < data.length; i += 4) if (data[i]! >= 128) total++;
  if (total === 0) return null;
  return pairFrom(found, meanL, swatches(data));
}

function pairFrom(found: Hue[], meanL: number, parts: Swatch[]): CoverColors {
  const dark = (la: number) => parts.find((c) => c.share >= 0.03 && c.l < 0.36 && la - c.l >= 0.2);
  const first = found[0];
  if (!first) {
    const a = hexFromOklab(clamp(meanL, 0.4, 0.8), 0, 0);
    const [, , la] = toHsl(a);
    const b = dark(la)?.hex ?? hexFromOklab(clamp(meanL * 0.6, 0.2, 0.45), 0, 0);
    return { a, b };
  }
  const [ha, sa, la] = toHsl(first.hex);
  const second = found[1] ?? null;
  const b = second?.hex ?? dark(la)?.hex ?? fromHsl(ha, clamp(sa, 0.25, 0.9), clamp(la * 0.7, 0.12, 0.5));
  const third = found[2];
  return third ? { a: first.hex, b, c: third.hex } : { a: first.hex, b };
}

/** The cover's main colour (for the optional dynamic accent): a grey for a cover without a hue; null for no picture. */
export function dominantColor(data: Uint8ClampedArray): string | null {
  return dominantPair(data)?.a ?? null;
}

/**
 * What a cover is made of, as roles the interface can wear. The three colours are the ones `dominantPair` finds (the
 * same `a`, `b` and, when it has one, `c`), so a hue is only ever one the picture really has; the neutrals are the grey,
 * black and white that cover enough of it. `paletteFromRoles` turns the roles into colours for a scheme.
 */
export interface CoverRoles {
  /** The cover's strongest hue; a grey for a cover without one. */
  primary: string;
  /** Its next hue, else the dark beside the primary, else the primary a little darker. */
  secondary: string;
  /** A third hue, else the cover's own light neutral (white type), else the primary lighter. */
  tertiary: string;
  /** The dark and the light neutral of the cover (each at least 3 % of it, grey, black or white), if it has one. */
  dark: string | null;
  light: string | null;
  /** Whether the cover has a hue at all. One without is neutral, and so is every role. */
  hued: boolean;
  /** How much of the picture is coloured (0-1): a black sleeve with a small red logo has little, a yellow one a lot. */
  colourShare: number;
}

/** Grey, black or white for our purposes: below the chroma at which `hues` counts a pixel as coloured. */
function isNeutral(hex: string): boolean {
  const [L, a, b] = toOklab(...parseHex(hex));
  return Math.hypot(a, b) < minChroma(L);
}

/** The roles of a picture; null for one with nothing in it. */
export function coverRoles(data: Uint8ClampedArray): CoverRoles | null {
  let total = 0;
  for (let i = 3; i < data.length; i += 4) if (data[i]! >= 128) total++;
  if (total === 0) return null;
  const { found, meanL, share } = hues(data);
  const parts = swatches(data);
  const pair = pairFrom(found, meanL, parts);
  // A cover's black or white is spread over several swatches (the edges of type and drawings blend into their
  // neighbours), so its dark and light neutrals are each the average of all the neutral swatches on that side.
  const neutrals = parts.filter((c) => isNeutral(c.hex));
  const side = (on: (c: Swatch) => boolean) => {
    const group = neutrals.filter(on);
    const covered = group.reduce((n, c) => n + c.share, 0);
    if (covered < 0.03) return null;
    const mean = (at: number) => group.reduce((n, c) => n + parseHex(c.hex)[at]! * c.share, 0) / covered;
    return toHex(mean(0), mean(1), mean(2));
  };
  const dark = side((c) => c.l < 0.4);
  const light = side((c) => c.l > 0.8);
  let tertiary = pair.c ?? light;
  if (!tertiary) {
    const [h, s, l] = toHsl(pair.a);
    const lighter = clamp(l + (l > 0.72 ? -0.14 : 0.14), 0.3, 0.86);
    tertiary = found.length > 0 ? fromHsl(deepHue(h, lighter), clamp(s, 0.25, 0.9), lighter) : hexFromOklab(clamp(meanL + 0.3, 0.6, 0.95), 0, 0);
  }
  return { primary: pair.a, secondary: pair.b, tertiary, dark, light, hued: found.length > 0, colourShare: share };
}

export function toHex(r: number, g: number, b: number): string {
  const c = (n: number) => Math.max(0, Math.min(255, Math.round(n))).toString(16).padStart(2, '0');
  return `#${c(r)}${c(g)}${c(b)}`;
}

function parseHex(hex: string): [number, number, number] {
  const h = hex.replace('#', '');
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}

/** WCAG relative luminance. */
export function luminance(hex: string): number {
  const [r, g, b] = parseHex(hex).map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

/** Nudges `hex` toward white (dark scheme) or black (light scheme) until it reads against `bg`. */
export function ensureContrastOn(hex: string, bg: string, scheme: 'dark' | 'light', min = 3): string {
  const target = scheme === 'dark' ? 255 : 0;
  let [r, g, b] = parseHex(hex);
  for (let i = 0; i < 20 && contrast(toHex(r, g, b), bg) < min; i++) {
    r += (target - r) * 0.12; g += (target - g) * 0.12; b += (target - b) * 0.12;
  }
  return toHex(r, g, b);
}

/** Same, against the default dark (#0f0f0f) or light (#ffffff) background. */
export function ensureContrast(hex: string, theme: 'dark' | 'light', min = 3): string {
  return ensureContrastOn(hex, theme === 'dark' ? '#0f0f0f' : '#ffffff', theme, min);
}

/** The text colour (near-black or white) that reads better on `bg`. */
export function readableOn(bg: string): string {
  return contrast('#ffffff', bg) >= contrast('#0f0f0f', bg) ? '#ffffff' : '#0f0f0f';
}

export const HEX = /^#[0-9a-f]{6}$/i;

/** `#abc` and `ABCDEF` become `#aabbcc` / `#abcdef`; anything else is null. */
export function normalizeHex(v: string): string | null {
  let h = v.trim().replace(/^#/, '').toLowerCase();
  if (/^[0-9a-f]{3}$/.test(h)) h = [...h].map((c) => c + c).join('');
  return /^[0-9a-f]{6}$/.test(h) ? `#${h}` : null;
}

/**
 * The centred square of a `w` x `h` picture: what the covers on screen show (they crop to a square too). YouTube's 16:9
 * stills carry the square cover art of a "Topic" upload in the middle, between two bars of a dark colour taken from the
 * art; those bars are almost half the picture and are not the cover, so they must not be read as its colour.
 */
export function centreSquare(w: number, h: number): { sx: number; sy: number; size: number } {
  const size = Math.max(1, Math.min(w, h));
  return { sx: Math.floor((w - size) / 2), sy: Math.floor((h - size) / 2), size };
}

function sizeOf(source: CanvasImageSource): [number, number] {
  if (typeof HTMLImageElement !== 'undefined' && source instanceof HTMLImageElement) return [source.naturalWidth, source.naturalHeight];
  const s = source as { width?: number; height?: number };
  return [s.width ?? 0, s.height ?? 0];
}

function pixelsOf(source: CanvasImageSource): Uint8ClampedArray | null {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 32;
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) return null;
  const [w, h] = sizeOf(source);
  if (w > 0 && h > 0) {
    const { sx, sy, size } = centreSquare(w, h);
    ctx.drawImage(source, sx, sy, size, size, 0, 0, 32, 32);
  } else {
    ctx.drawImage(source, 0, 0, 32, 32);
  }
  return ctx.getImageData(0, 0, 32, 32).data;
}

const sampleRoles = (source: CanvasImageSource): CoverRoles | null => {
  const px = pixelsOf(source);
  return px ? coverRoles(px) : null;
};
const samplePair = (source: CanvasImageSource): CoverColors | null => {
  const px = pixelsOf(source);
  return px ? dominantPair(px) : null;
};

const rolesCache = new Map<string, CoverRoles>();
const COLOR_CACHE_MAX = 64;

/**
 * Loads a cover and returns its roles (its main colour is `primary`), or null if it cannot be had. It asks for the same
 * small images the covers on screen use (https, the sized or still variant) and moves on to the next one when a picture
 * is missing. The page can only read an image's pixels when the image host allows it; when it does not, `fetchBytes`
 * (the app fetching the picture itself) is used instead. A cover's roles are remembered, so a song that comes round
 * again costs nothing.
 */
export async function coverRolesFromImage(url: string, fetchBytes?: (url: string) => Promise<ArrayBuffer>): Promise<CoverRoles | null> {
  const known = rolesCache.get(url);
  if (known) return known;
  const found = await readColors(url, fetchBytes, sampleRoles);
  if (found) {
    if (rolesCache.size >= COLOR_CACHE_MAX) rolesCache.delete(rolesCache.keys().next().value as string);
    rolesCache.set(url, found);
  }
  return found;
}

const pairCache = new Map<string, CoverColors>();
const pending = new Map<string, Promise<CoverColors | null>>();

/**
 * A cover's two colours (for the "Tune in" cards and the feature card's looks), read the way `accentFromImage` reads
 * one. Remembered per cover; several cards asking for the same cover at once share one read.
 */
export function coverColors(url: string, fetchBytes?: (url: string) => Promise<ArrayBuffer>): Promise<CoverColors | null> {
  const known = pairCache.get(url);
  if (known) return Promise.resolve(known);
  const running = pending.get(url);
  if (running) return running;
  const job = readColors(url, fetchBytes, samplePair)
    .then((found) => {
      if (found) {
        if (pairCache.size >= COLOR_CACHE_MAX * 2) pairCache.delete(pairCache.keys().next().value as string);
        pairCache.set(url, found);
      }
      return found;
    })
    .finally(() => pending.delete(url));
  pending.set(url, job);
  return job;
}

/** The colours of a cover already read (no waiting), for something that is drawn again. */
export const knownCoverColors = (url: string): CoverColors | undefined => pairCache.get(url);

async function readColors<T>(url: string, fetchBytes: ((url: string) => Promise<ArrayBuffer>) | undefined, sample: (source: CanvasImageSource) => T | null): Promise<T | null> {
  for (const candidate of thumbCandidates(url, 64).filter((u) => !isKnownMissing(u))) {
    try {
      const img = new Image();
      img.crossOrigin = 'anonymous';
      img.src = candidate;
      await img.decode();
      if (isMissingStill(candidate, img.naturalWidth, img.naturalHeight)) {
        noteMissing(candidate);
        continue;
      }
      const found = sample(img);
      if (found) return found;
      continue;
    } catch {
      /* not readable from the page (no CORS answer) or not there: ask the app for the picture */
    }
    if (!fetchBytes) continue;
    try {
      const bitmap = await createImageBitmap(new Blob([await fetchBytes(candidate)]));
      try {
        if (isMissingStill(candidate, bitmap.width, bitmap.height)) {
          noteMissing(candidate);
          continue;
        }
        const found = sample(bitmap);
        if (found) return found;
        continue;
      } finally {
        bitmap.close();
      }
    } catch {
      /* this one is not there either: try the next */
    }
  }
  return null;
}

function toHsl(hex: string): [number, number, number] {
  const [r, g, b] = parseHex(hex).map((v) => v / 255) as [number, number, number];
  const max = Math.max(r, g, b), min = Math.min(r, g, b);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = d / (1 - Math.abs(2 * l - 1));
  const h = max === r ? ((g - b) / d + (g < b ? 6 : 0)) : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [h * 60, s, l];
}

function fromHsl(h: number, s: number, l: number): string {
  const a = s * Math.min(l, 1 - l);
  const f = (n: number) => {
    const k = (n + h / 30) % 12;
    return l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1));
  };
  return toHex(f(0) * 255, f(8) * 255, f(4) * 255);
}

const clamp = (n: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, n));

/**
 * A yellow made dark is not a dark yellow: at a low lightness the hue of yellow (60 degrees) reads as olive, a green. A
 * colour of that hue is turned toward amber the darker it gets, so it stays the gold or the bronze the cover shows.
 */
export function deepHue(h: number, l: number): number {
  const weight = clamp((74 - h) / 10, 0, 1) * (h >= 48 ? 1 : 0);
  if (weight === 0) return h;
  return h - clamp((0.56 - l) / 0.26, 0, 1) * 0.85 * weight * (h - 40);
}

/** `a` moved `t` (0-1) of the way to `b`, in sRGB. */
export function mixHex(a: string, b: string, t: number): string {
  const [ar, ag, ab] = parseHex(a);
  const [br, bg, bb] = parseHex(b);
  return toHex(ar + (br - ar) * t, ag + (bg - ag) * t, ab + (bb - ab) * t);
}

/** The OKLCH chroma below which a colour is grey for a theme: its roles then have none. */
const GREY_CHROMA = 0.02;
/** How much chroma an accent may have: enough to be a colour, not so much that it buzzes. */
const accentChroma = (c: number) => (c < GREY_CHROMA ? c * 0.5 : clamp(c * 1.1, 0.085, 0.18));
/** The OKLCH chroma of the surfaces of a fully coloured theme. */
const SURFACE_CHROMA = { dark: 0.032, light: 0.016 } as const;

/**
 * The tone of every surface and text colour, by scheme. With `ACCENT_TONES` they fix every contrast in advance: text is
 * at least 55 tones from the raised panels, secondary text and accents at least 40 (`tonal.ts` says why that is enough).
 */
const SURFACE_TONES = {
  dark: { bg: 6, surface: 10.5, surface2: 17, line: 30, fg: 95, muted: 76 },
  light: { bg: 97, surface: 94, surface2: 89.5, line: 80, fg: 10, muted: 34 },
} as const;

/** The band an accent's tone is held in, so it keeps the cover's own lightness where that reads. */
const ACCENT_TONES = {
  dark: { primary: [70, 85], secondary: [61, 70], tertiary: [86, 92] },
  light: { primary: [33, 44], secondary: [24, 32], tertiary: [36, 45] },
} as const;
/** A grey cover's roles can only stand apart by tone. */
const GREY_TONES = {
  dark: { primary: [76, 80], secondary: [60, 64], tertiary: [92, 94] },
  light: { primary: [38, 42], secondary: [18, 22], tertiary: [28, 31] },
} as const;

/**
 * Orange to olive (OKLCH hue around 75) turns to mud on large dark surfaces long before other hues look coloured at all,
 * so dark surfaces take less of it: a share of the chroma, least in the middle of that range.
 */
const quieted = (hue: number) => 1 - 0.55 * clamp(1 - Math.abs(hue - 75) / 55, 0, 1);

/** The surfaces, lines and text of a theme tinted with `hue` at `strength` (0 neutral grey, 1 fully). */
function layers(hue: number, strength: number, scheme: Scheme) {
  const c = SURFACE_CHROMA[scheme] * strength * (scheme === 'dark' ? quieted(hue) : 1);
  const t = SURFACE_TONES[scheme];
  return {
    bg: toneColor(hue, c, t.bg),
    surface: toneColor(hue, c * 1.05, t.surface),
    surface2: toneColor(hue, c * 1.15, t.surface2),
    line: toneColor(hue, c * 1.2, t.line),
    fg: toneColor(hue, c * 0.35, t.fg),
    muted: toneColor(hue, c * 0.8, t.muted),
  };
}

const accentOf = (source: Oklch, band: readonly [number, number]) =>
  toneColor(source.hue, accentChroma(source.chroma), clamp(source.tone, band[0], band[1]));

/**
 * A whole theme from one colour (the cover's): background, panels, lines, text and accent all take its hue. Dark or
 * light follows `scheme`. Every colour is placed by tone, so it reads whatever the hue.
 */
export function paletteFromArt(art: string, scheme: Scheme): ThemeColors {
  const source = toneChromaHue(art);
  const grey = source.chroma < GREY_CHROMA;
  const layer = layers(source.hue, grey ? 0 : 1, scheme);
  const accent = accentOf(grey ? { ...source, chroma: 0 } : source, (grey ? GREY_TONES : ACCENT_TONES)[scheme].primary);
  return { ...layer, accent };
}

/** A theme made of a cover's roles: the palette as `paletteFromArt` makes it, and the two colours the rest of the interface wears. */
export interface RolePalette {
  /** Surfaces and text from the cover's neutrals, the accent from its primary. */
  colors: ThemeColors;
  /** The secondary: the second stop of gradients, fills such as the seek bar. */
  accent2: string;
  /** The tertiary: small highlights. */
  accent3: string;
}

/**
 * The palette for a cover's roles. The surfaces take the primary's hue only as far as the picture is coloured (a grey
 * cover is exactly grey, a black one with a small red logo hardly tinted, a yellow one clearly warm). The three accents
 * are the three roles at the tones of their scheme. A neutral role that cannot be worn (a black one on a dark page) is
 * the primary's hue at that tone instead: a hue the cover has, never one turned around the wheel.
 */
export function paletteFromRoles(roles: CoverRoles, scheme: Scheme): RolePalette {
  const dark = scheme === 'dark';
  const first = toneChromaHue(roles.primary);
  const strength = roles.hued ? clamp(roles.colourShare / 0.35, 0.25, 1) : 0;
  const bands = (roles.hued ? ACCENT_TONES : GREY_TONES)[scheme];
  const wear = (hex: string, band: readonly [number, number], shade: number) => {
    if (!roles.hued) return toneColor(0, 0, clamp(toneChromaHue(hex).tone, band[0], band[1]));
    if (!isNeutral(hex)) return accentOf(toneChromaHue(hex), band);
    const y = luminance(hex);
    // The cover's own white (on a dark page) or black (on a light one) is worn as it is; the other one cannot be.
    if (dark ? y >= 0.2 : y <= 0.5) return toneColor(0, 0, clamp(toneChromaHue(hex).tone, band[0], band[1]));
    return toneColor(first.hue, accentChroma(first.chroma) * 0.8, clamp(shade, band[0], band[1]));
  };
  const accent = wear(roles.primary, bands.primary, first.tone);
  let accent2 = wear(roles.secondary, bands.secondary, dark ? 0 : 100);
  let accent3 = wear(roles.tertiary, bands.tertiary, 100);
  // A cover of one hue gives roles of the same colour: the bands keep their tones apart, this keeps them from meeting.
  if (accent2 === accent) accent2 = toneColor(first.hue, accentChroma(first.chroma), bands.secondary[0]);
  if (accent3 === accent) accent3 = toneColor(first.hue, accentChroma(first.chroma) * 0.7, bands.tertiary[1]);
  return { colors: { ...layers(first.hue, strength, scheme), accent }, accent2, accent3 };
}

/** `hex` with its saturation and lightness held inside the given ranges (a grey one stays grey). */
function tone(hex: string, sat: [number, number], light: [number, number]): string {
  const [h, s, l] = toHsl(hex);
  const lightness = clamp(l, light[0], light[1]);
  return fromHsl(deepHue(h, lightness), s < 0.08 ? s : clamp(s, sat[0], sat[1]), lightness);
}

/** The two colours of a "Tune in" card's gradient: the cover's, deepened until white words read on both (WCAG 4.5:1). */
export function cardTones(c: CoverColors): CoverColors {
  return {
    a: ensureContrastOn(tone(c.a, [0.4, 0.85], [0.26, 0.42]), '#ffffff', 'light', 4.5),
    b: ensureContrastOn(tone(c.b, [0.35, 0.8], [0.14, 0.3]), '#ffffff', 'light', 4.5),
  };
}

/**
 * The three colours a feature card's looks are painted with: lively, the third the cover's own when it has one, else a
 * lighter turn of the first (a few degrees, away from green, so yellow stays gold and does not drift into lime).
 */
export function heroTones(c: CoverColors): { a: string; b: string; c: string } {
  const a = tone(c.a, [0.45, 0.9], [0.4, 0.62]);
  const b = tone(c.b, [0.4, 0.85], [0.35, 0.58]);
  if (c.c) return { a, b, c: tone(c.c, [0.4, 0.85], [0.4, 0.58]) };
  const [h, s, l] = toHsl(a);
  const turned = (h + (h >= 45 && h < 200 ? -14 : 14) + 360) % 360;
  const lightness = clamp(l + 0.08, 0.4, 0.66);
  return { a, b, c: fromHsl(deepHue(turned, lightness), s < 0.08 ? s : clamp(s, 0.4, 0.85), lightness) };
}

/** What the native window frame wears: its border, and (with the Windows title bar) the bar and its text. */
export interface WindowTint {
  border: string;
  caption: string;
  text: string;
}

export function windowTint(c: ThemeColors): WindowTint {
  return { border: mixHex(c.line, c.accent, 0.55), caption: c.bg, text: c.fg };
}
