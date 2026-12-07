import { prefersReducedMotion } from './motion';
import { linearEasing, simulateSpring, supportsLinearEasing, type SpringSpec } from './spring';

/**
 * The "needle": one mark behind a row of toggles (genre chips, section tabs) that paints the chosen one and springs from
 * the old choice to the new one, so the eye follows the change instead of seeing one item go dark and another light. It
 * is placed without motion when the row first shows, when it re-wraps or resizes, and when reduced motion is asked for.
 * One-shot: nothing runs while the row is still.
 */
export const NEEDLE_SPRING: SpringSpec = { stiffness: 420, damping: 30 };

const CHOSEN = '[aria-pressed="true"], [aria-selected="true"]';

export interface NeedleRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Where the needle sits under `el`: over all of it, or as a bar `bar` px thick along its bottom edge. */
export function needleRect(el: HTMLElement, bar = 0): NeedleRect {
  const h = bar > 0 ? bar : el.offsetHeight;
  return { x: el.offsetLeft, y: el.offsetTop + el.offsetHeight - h, w: el.offsetWidth, h };
}

export function needleFrame(r: NeedleRect): Keyframe {
  return { transform: `translate(${r.x}px, ${r.y}px)`, width: `${r.w}px`, height: `${r.h}px` };
}

export interface NeedleOptions {
  /** Anything that changes when the choice does (the chosen id). */
  key: unknown;
  /** A bar this many px thick along the bottom of the chosen item instead of a mark behind all of it. */
  bar?: number;
}

/**
 * Svelte action for the row. It adds the needle as the row's first child and sets `data-needle` on the row once it is
 * placed (until then the chosen item paints itself, so nothing is ever unmarked).
 */
export function needle(node: HTMLElement, options: NeedleOptions) {
  let bar = options.bar ?? 0;
  const mark = document.createElement('span');
  mark.className = 'needle';
  mark.setAttribute('aria-hidden', 'true');
  node.prepend(mark);
  let at: NeedleRect | null = null;

  function place(animate: boolean) {
    const on = node.querySelector<HTMLElement>(CHOSEN);
    if (!on) {
      at = null;
      node.removeAttribute('data-needle');
      return;
    }
    const to = needleRect(on, bar);
    const from = at;
    at = to;
    Object.assign(mark.style, needleFrame(to));
    node.setAttribute('data-needle', '');
    if (!animate || !from || (from.x === to.x && from.y === to.y && from.w === to.w) || prefersReducedMotion()) return;
    if (typeof mark.animate !== 'function' || !supportsLinearEasing()) return;
    const run = simulateSpring(NEEDLE_SPRING, 0);
    mark.animate([needleFrame(from), needleFrame(to)], { duration: run.duration, easing: linearEasing(run) });
  }

  place(false);
  const watch = typeof ResizeObserver === 'function' ? new ResizeObserver(() => place(false)) : null;
  watch?.observe(node);
  return {
    update(next: NeedleOptions) {
      bar = next.bar ?? 0;
      place(true);
    },
    destroy() {
      watch?.disconnect();
      mark.remove();
      node.removeAttribute('data-needle');
    },
  };
}
