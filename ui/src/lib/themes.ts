import { HEX, contrast, normalizeHex, readableOn } from './color';

/** How far apart the strongest and weakest channel are (0 for greys; 8 or more is visibly tinted, even when dark). */
function chroma(hex: string): number {
  const n = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
  return Math.max(...n) - Math.min(...n);
}

export type Scheme = 'dark' | 'light';

/** The seven colours a theme is made of. Everything else (button text, overlays) is derived from them. */
export interface ThemeColors {
  /** Page background. */
  bg: string;
  /** Panels and cards. */
  surface: string;
  /** Raised or selected things, menus, slider tracks. */
  surface2: string;
  /** Dividers. */
  line: string;
  /** Main text. */
  fg: string;
  /** Secondary text and icons. */
  muted: string;
  /** Highlights: seek bar, liked heart, focus ring. */
  accent: string;
}

export type ColorKey = keyof ThemeColors;

export interface ThemeDef {
  id: string;
  name: string;
  /** Whether it is a dark or a light theme: decides form controls, scroll bars and the window frame. */
  scheme: Scheme;
  colors: ThemeColors;
  description?: string;
  builtin?: boolean;
}

export const COLOR_FIELDS: { key: ColorKey; label: string; hint: string }[] = [
  { key: 'bg', label: 'Background', hint: 'The page behind everything' },
  { key: 'surface', label: 'Panels', hint: 'Cards, the player bar, hovered rows' },
  { key: 'surface2', label: 'Raised', hint: 'Menus, selected rows, slider tracks' },
  { key: 'line', label: 'Dividers', hint: 'Thin lines between areas' },
  { key: 'fg', label: 'Text', hint: 'Titles and body text' },
  { key: 'muted', label: 'Secondary text', hint: 'Artists, durations, icons' },
  { key: 'accent', label: 'Accent', hint: 'Seek bar, likes, focus ring' },
];

const t = (id: string, name: string, scheme: Scheme, description: string, c: string): ThemeDef => {
  const [bg, surface, surface2, line, fg, muted, accent] = c.split(' ') as [string, string, string, string, string, string, string];
  return { id, name, scheme, description, builtin: true, colors: { bg, surface, surface2, line, fg, muted, accent } };
};

/**
 * Built in: five dark and five light, each with its own background and accent so no two read alike. Graphite and gold
 * is an original palette in the spirit of the colour schemes the MusicBee skin community makes (grey with gold), not a
 * copy of any particular skin.
 */
export const BUILTIN_THEMES: ThemeDef[] = [
  // Dark
  t('dark', 'Studio', 'dark', 'Violet-black with a warm coral accent (the default)', '#0e0c15 #171421 #221e2e #2f2a3d #f5f2fa #a09bb0 #ff6b5e'),
  t('ink', 'Ink', 'dark', 'Blue-black ink with a signal-lime accent (the look of 0.7)', '#0c1017 #141a22 #1e2631 #28313e #e9eef5 #92a0b3 #c6f135'),
  t('oled', 'OLED black', 'dark', 'Pure black, easy on OLED screens', '#000000 #0a0a0a #1a1a1a #262626 #f2f2f2 #9a9a9a #ff5c6a'),
  t('deepblue', 'Deep blue', 'dark', 'Blue with violet highlights', '#0b1426 #111d36 #1b2a4a #243558 #e8eefc #9fb0d3 #8b7bff'),
  t('graphitegold', 'Graphite and gold', 'dark', 'Warm grey with cream text and gold', '#1c1c1a #252522 #33332e #3d3d37 #f1e7c6 #aaa58d #d4a72c'),
  // Light
  t('light', 'Daylight', 'light', 'Warm paper with a deep vermilion accent (the default light one)', '#f5f2ec #ece7df #e0dacf #cfc8bb #1a1720 #5a5560 #a63d12'),
  t('frost', 'Frost', 'light', 'Soft grey-white with a deep olive-lime accent (the look of 0.7)', '#f2f3f0 #e8eae5 #dcdfd8 #c9cdc3 #12140f #565b50 #4d7c0f'),
  t('sky', 'Sky', 'light', 'Light blue with violet highlights', '#f3f8ff #e6f0fc #d5e5f8 #c3d7ee #14233b #50627f #6b4fd8'),
  t('rose', 'Rose', 'light', 'Blush pink with a raspberry accent', '#fff5f7 #fde8ed #f9d6df #efc3cf #2a1018 #6e4a56 #be185d'),
  t('mint', 'Mint', 'light', 'Pale green with a deep teal accent', '#f1faf5 #e3f3ea #d2e9dc #bfdcca #10241a #4a6556 #0f766e'),
];

/**
 * Built-in themes that earlier versions had and this one does not, each with the kept theme of the same scheme that is
 * closest to it (by background first, then accent). A saved choice of one of them moves to that theme.
 */
export const RETIRED_THEMES: Readonly<Record<string, string>> = {
  turquoise: 'ink',
  forest: 'ink',
  abyss: 'ink',
  steel: 'deepblue',
  midnightsun: 'deepblue',
  amethyst: 'dark',
  synthwave: 'dark',
  crimson: 'oled',
  ember: 'graphitegold',
  paper: 'light',
  sandstone: 'light',
  lemonade: 'light',
  silver: 'frost',
  lavender: 'sky',
};

/** A saved theme id as this version knows it: a retired built-in becomes the kept theme nearest to it. */
export function keptThemeId(id: string): string {
  return RETIRED_THEMES[id] ?? id;
}

export const DEFAULT_DARK_ID = 'dark';
export const DEFAULT_LIGHT_ID = 'light';
export const MAX_CUSTOM_THEMES = 30;

/** The CSS variables `app.css` reads (`--t-*`), derived from a theme's seven colours. */
export function themeVars(colors: ThemeColors, more?: { accent2: string; accent3: string }): Record<string, string> {
  return {
    '--t-bg': colors.bg,
    '--t-surface': colors.surface,
    '--t-surface-2': colors.surface2,
    '--t-line': colors.line,
    '--t-fg': colors.fg,
    '--t-muted': colors.muted,
    '--t-accent': colors.accent,
    // Opaque twins that stay solid on Windows 11 Mica (which makes the page background transparent).
    '--t-solid': colors.bg,
    '--t-solid-2': colors.surface2,
    // Text on a button filled with the text colour, and on one filled with the accent.
    '--t-on-fg': readableOn(colors.fg),
    '--t-on-accent': readableOn(colors.accent),
    // On Windows 11 Mica a grey background lets the backdrop show through fully; a coloured one tints it.
    '--t-mica-tint': chroma(colors.bg) < 8 ? '0%' : '70%',
    // The cover's other colours, when it colours the app with several: the second stop of gradients and fills, and small highlights.
    ...(more && { '--t-accent-2': more.accent2, '--t-accent-3': more.accent3, '--t-on-accent-2': readableOn(more.accent2) }),
  };
}

export interface ContrastCheck {
  label: string;
  ratio: number;
  min: number;
  ok: boolean;
}

/** The pairings that decide whether a theme is readable (WCAG contrast ratios). */
export function contrastChecks(c: ThemeColors): ContrastCheck[] {
  const check = (label: string, a: string, b: string, min: number): ContrastCheck => {
    const ratio = contrast(a, b);
    return { label, ratio, min, ok: ratio >= min };
  };
  return [
    check('Text on background', c.fg, c.bg, 4.5),
    check('Text on panels', c.fg, c.surface, 4.5),
    check('Secondary text on background', c.muted, c.bg, 4.5),
    check('Secondary text on raised', c.muted, c.surface2, 3),
    check('Accent on background', c.accent, c.bg, 3),
  ];
}

const COLOR_KEYS = COLOR_FIELDS.map((f) => f.key);

/** A theme from untrusted data (saved settings, pasted text); null if it is not usable. */
export function sanitizeTheme(raw: unknown): ThemeDef | null {
  if (typeof raw !== 'object' || raw === null) return null;
  const r = raw as Record<string, unknown>;
  const name = typeof r.name === 'string' ? r.name.trim().slice(0, 40) : '';
  const scheme = r.scheme === 'light' || r.scheme === 'dark' ? r.scheme : null;
  const cr = r.colors;
  if (!name || !scheme || typeof cr !== 'object' || cr === null) return null;
  const colors = {} as ThemeColors;
  for (const k of COLOR_KEYS) {
    const v = (cr as Record<string, unknown>)[k];
    const hex = typeof v === 'string' ? normalizeHex(v) : null;
    if (!hex) return null;
    colors[k] = hex;
  }
  const id = typeof r.id === 'string' && /^[a-z0-9-]{1,40}$/.test(r.id) ? r.id : '';
  return { id, name, scheme, colors };
}

export function exportTheme(def: ThemeDef): string {
  return JSON.stringify({ pyxeeTheme: 1, name: def.name, scheme: def.scheme, colors: def.colors }, null, 2);
}

/** Reads text produced by `exportTheme`; throws a sentence the UI can show. */
export function parseThemeText(text: string): ThemeDef {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    throw new Error("That isn't theme text. Paste what Export copied.");
  }
  const def = sanitizeTheme(raw);
  if (!def) throw new Error('That theme is missing a name, a dark/light setting or one of its colours.');
  return { ...def, id: '' };
}

export function isHexColor(v: string): boolean {
  return HEX.test(v);
}
