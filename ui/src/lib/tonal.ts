// Tonal palettes: one hue and chroma at any "tone", where tone is CIE L* (0 black, 100 white).
//
// The idea is the one behind Material's dynamic colour (HCT: hue and chroma from a perceptual space, tone = L*): since
// L* is a function of relative luminance alone, the WCAG contrast between two tones is known before a colour is chosen,
// for every hue. Pyxee uses OKLCH (Björn Ottosson, 2020) for hue and chroma, and solves for the OKLab lightness whose
// sRGB colour has exactly the luminance the tone asks for. A colour a screen cannot show keeps its tone and hue and
// gives up chroma.

/** sRGB (0-255) to OKLab, the colour space where equal steps look equal. */
export function toOklab(r: number, g: number, b: number): [number, number, number] {
  const lin = (v: number) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  const [lr, lg, lb] = [lin(r), lin(g), lin(b)];
  const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb);
  const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb);
  const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb);
  return [
    0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
    1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
    0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
  ];
}

/** OKLab to linear sRGB (0-1; outside that range when the colour does not exist on a screen). */
function oklabToLinear(L: number, a: number, b: number): [number, number, number] {
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ];
}

/** The linear sRGB colour of an OKLab one, with the chroma reduced (by bisection) until a screen can show it. */
function fitted(L: number, a: number, b: number): [number, number, number] {
  const fits = (rgb: [number, number, number]) => rgb.every((v) => v >= -0.0005 && v <= 1.0005);
  let rgb = oklabToLinear(L, a, b);
  if (!fits(rgb)) {
    let lo = 0, hi = 1;
    for (let i = 0; i < 14; i++) {
      const mid = (lo + hi) / 2;
      if (fits(oklabToLinear(L, a * mid, b * mid))) lo = mid;
      else hi = mid;
    }
    rgb = oklabToLinear(L, a * lo, b * lo);
  }
  return rgb.map((v) => Math.max(0, Math.min(1, v))) as [number, number, number];
}

function encode([r, g, b]: [number, number, number]): string {
  const gamma = (c: number) => (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055) * 255;
  return `#${[r, g, b].map((v) => Math.max(0, Math.min(255, Math.round(gamma(v)))).toString(16).padStart(2, '0')).join('')}`;
}

/** An OKLab colour as hex; one a screen cannot show keeps its lightness and hue and gives up chroma until it fits. */
export function hexFromOklab(L: number, a: number, b: number): string {
  return encode(fitted(L, a, b));
}

/** Relative luminance (WCAG, CIE Y) of a tone. */
export function luminanceOfTone(tone: number): number {
  return tone > 8 ? ((tone + 16) / 116) ** 3 : tone / 903.2963;
}

/** The tone (CIE L*) of a relative luminance. */
export function toneOfLuminance(y: number): number {
  return y > 0.008856 ? 116 * Math.cbrt(y) - 16 : 903.2963 * y;
}

export interface Oklch {
  /** CIE L* of the colour. */
  tone: number;
  chroma: number;
  /** Degrees. */
  hue: number;
}

/** A hex colour as tone, OKLCH chroma and OKLCH hue. */
export function toneChromaHue(hex: string): Oklch {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)) as [number, number, number];
  const [, a, bb] = toOklab(r, g, b);
  const lin = (v: number) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return {
    tone: toneOfLuminance(0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)),
    chroma: Math.hypot(a, bb),
    hue: ((Math.atan2(bb, a) * 180) / Math.PI + 360) % 360,
  };
}

const clamp = (n: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, n));

/**
 * A yellow made dark reads as olive, a green nobody saw in the picture. Yellows (OKLCH hue about 80 to 115) are turned
 * toward amber the darker the tone, so they stay gold or bronze.
 */
export function warmedHue(hue: number, tone: number): number {
  const weight = clamp((hue - 68) / 14, 0, 1) * clamp((124 - hue) / 8, 0, 1);
  if (weight === 0) return hue;
  return hue - weight * clamp((74 - tone) / 30, 0, 1) * Math.max(0, hue - 72);
}

const cache = new Map<string, string>();

/** The colour of hue `hue` and (at most) OKLCH chroma `chroma` at `tone`. */
export function toneColor(hue: number, chroma: number, tone: number): string {
  const key = `${hue.toFixed(1)}/${chroma.toFixed(4)}/${tone}`;
  const known = cache.get(key);
  if (known) return known;
  const wanted = luminanceOfTone(clamp(tone, 0, 100));
  const rad = (warmedHue(hue, tone) * Math.PI) / 180;
  const a = chroma * Math.cos(rad), b = chroma * Math.sin(rad);
  let lo = 0, hi = 1;
  let rgb = fitted(0, 0, 0);
  for (let i = 0; i < 22; i++) {
    const mid = (lo + hi) / 2;
    rgb = fitted(mid, a, b);
    if (0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2] < wanted) lo = mid;
    else hi = mid;
  }
  const hex = encode(rgb);
  if (cache.size > 2048) cache.clear();
  cache.set(key, hex);
  return hex;
}
