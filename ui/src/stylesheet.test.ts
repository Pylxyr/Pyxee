import { readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { readStylesheet, stylesheetParts } from './test-stylesheet';

describe('the stylesheet', () => {
  it('app.css imports every file of styles/ once, after Tailwind', () => {
    const files = readdirSync(resolve(process.cwd(), 'src/styles')).filter((f) => f.endsWith('.css'));
    const parts = stylesheetParts();
    expect(new Set(parts).size).toBe(parts.length);
    expect([...parts].sort()).toEqual(files.map((f) => `styles/${f}`).sort());
    expect(readStylesheet().startsWith("@import 'tailwindcss';\n")).toBe(true);
  });

  it('keeps tokens and components first and listening overrides after the shell', () => {
    const parts = stylesheetParts();
    expect(parts[0]).toBe('styles/tokens.css');
    expect(parts[1]).toBe('styles/components.css');
    expect(parts.slice(-3)).toEqual(['styles/shell.css', 'styles/listening.css', 'styles/reading.css']);
  });

  it('reads as one sheet with no import of ours left in it', () => {
    const css = readStylesheet();
    expect(css).not.toMatch(/@import '\.\//);
    expect(css).toMatch(/@layer components \{/);
    expect(css.split('\n').length).toBeGreaterThan(5000);
  });

  it('keeps every keyboard focus ring visible in high-contrast mode', () => {
    // Windows high-contrast mode drops box-shadows. A focus ring drawn only with one, after `outline: none`, vanishes
    // there unless a `forced-colors` rule gives that element an outline back.
    const css = readStylesheet().replace(/\/\*[\s\S]*?\*\//g, '');
    const forced = [...css.matchAll(/@media \(forced-colors: active\) \{([\s\S]*?)\n\}/g)].map((m) => m[1]).join('\n');
    const bodies = new Map<string, string>();
    for (const [, selectors, body] of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
      for (const selector of selectors!.split(',').map((s) => s.trim())) {
        if (selector.includes(':focus-visible')) bodies.set(selector, (bodies.get(selector) ?? '') + body);
      }
    }
    const lost = [...bodies]
      .filter(([, body]) => /outline:\s*none/.test(body) && /box-shadow:[^;]*var\(--accent\)/.test(body))
      .map(([selector]) => selector)
      .filter((selector) => !forced.includes(selector));
    expect(lost).toEqual([]);
  });
});
