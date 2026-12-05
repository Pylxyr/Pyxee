import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

/**
 * The one rule that stays: nothing may render without end. A playing window must be able to go quiet, so no frame is
 * drawn unless something visibly changes; an animation that never ends keeps the CPU and the GPU busy for as long as a
 * song plays. Anything else (one-shot animations, transitions, shadows, gradients, even blur) costs nothing once it has
 * played, so it is not limited here. An exception to the rule goes in the allow-list below WITH its reason.
 */

// vitest runs from the ui folder
const raw = readFileSync(resolve(process.cwd(), 'src/app.css'), 'utf8');
const css = raw.replace(/\/\*[\s\S]*?\*\//g, '');
const sources = import.meta.glob('../**/*.svelte', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;

/** Innermost `selector { declarations }` blocks (keyframe steps included), with the at-rule they sit in, if any. */
function blocks(text: string): { selector: string; body: string; at: string }[] {
  const out: { selector: string; body: string; at: string }[] = [];
  const re = /([^{}]+)\{([^{}]*)\}/g;
  for (const m of text.matchAll(re)) {
    const before = text.slice(0, m.index);
    // The at-rule this block is in: the last unclosed `@keyframes name {`.
    let depth = 0;
    let at = '';
    for (let i = before.length - 1; i >= 0; i--) {
      if (before[i] === '}') depth++;
      else if (before[i] === '{') {
        if (depth === 0) {
          const head = before.slice(before.lastIndexOf('}', i) + 1, i).trim();
          if (head.startsWith('@keyframes')) {
            at = head;
            break;
          }
        } else depth--;
      }
    }
    out.push({ selector: m[1]!.trim().replace(/\s+/g, ' '), body: m[2]!, at });
  }
  return out;
}
const all = blocks(css);

/** The CSS properties a `@keyframes name` sets. */
function keyframeProps(name: string): string[] {
  return [...new Set(all.filter((b) => b.at === `@keyframes ${name}`).flatMap((b) => [...b.body.matchAll(/([a-z-]+)\s*:/g)].map((m) => m[1]!)))];
}

/** Animations that run without end, by the rule that starts them. Each is transform- or opacity-only (checked below) and
 *  exists only while something is genuinely waiting, never in the state a playing, healthy window is in. */
const ENDLESS_ALLOWED: Record<string, { animation: string; why: string }> = {
  '.skeleton::after': { animation: 'sheen', why: 'placeholder shimmer: only while a list is loading (a finite wait); transform only' },
  '.uprog-track.indeterminate .uprog-fill': { animation: 'uprog-slide', why: 'update download whose size is not known: only during an update; transform only' },
  '.spinner': { animation: 'spin', why: 'play button while a song is loading (a finite wait); transform only' },
};

describe('nothing runs without end that the page does not need', () => {
  const endless = all.filter((b) => /\binfinite\b/.test(b.body));

  it('only the allow-listed waiting states animate forever, and only with transform or opacity', () => {
    const unexpected = endless.filter((b) => !(b.selector in ENDLESS_ALLOWED)).map((b) => b.selector);
    expect(unexpected, 'a never-ending animation: allow-list it with a reason, or make it finish').toEqual([]);
    for (const b of endless) {
      const name = /animation(?:-name)?:\s*([\w-]+)/.exec(b.body)?.[1];
      expect(name, b.selector).toBe(ENDLESS_ALLOWED[b.selector]!.animation);
      const props = keyframeProps(name!);
      expect(props.length, `${name} has keyframes`).toBeGreaterThan(0);
      expect(props.filter((p) => p !== 'transform' && p !== 'opacity'), `${name} must only change transform/opacity`).toEqual([]);
    }
  });

  it('every allow-list entry is still used (a stale entry would hide a future exception)', () => {
    for (const selector of Object.keys(ENDLESS_ALLOWED)) expect(endless.some((b) => b.selector === selector), selector).toBe(true);
  });
});

describe('components', () => {
  it('have no style block or utility class that animates forever', () => {
    for (const [path, text] of Object.entries(sources)) {
      expect(text, path).not.toMatch(/\banimate-(spin|pulse|bounce|ping)\b/);
      for (const style of text.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)) {
        expect(style[1], path).not.toMatch(/infinite/);
      }
    }
  });
});
