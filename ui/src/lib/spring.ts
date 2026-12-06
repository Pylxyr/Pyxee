/**
 * Spring physics for what a hand lets go of (the player sheet). The motion is worked out here, as a real damped spring
 * carrying the speed the pointer had when it was released, and then handed to the browser as ONE Web Animations
 * transform with a `linear()` easing made of the samples. The compositor plays it and it ends by itself: no timer and
 * no per-frame script, before or after.
 */

export interface SpringSpec {
  /** Pull towards the target, per unit of distance (1/s^2, for a mass of 1). */
  stiffness: number;
  /** Resistance to speed (1/s). Below `2 * sqrt(stiffness)` the spring overshoots and rings; at it, it just arrives. */
  damping: number;
}

/** The sheet: arrives briskly and overshoots by about 1.5 % and rings once, so a release feels pushed rather than eased. */
export const SHEET_SPRING: SpringSpec = { stiffness: 340, damping: 30 };

/** Longest a settle may last, whatever the numbers say. */
const MAX_MS = 1200;
const SUBSTEP_S = 0.001;

export interface SpringRun {
  /** Position over time, 0 at the start and 1 at the target, one sample per `stepMs`. The last sample is exactly 1. */
  samples: number[];
  stepMs: number;
  /** Total time in ms: `(samples.length - 1) * stepMs`. */
  duration: number;
}

/**
 * A spring from 0 to 1. `v0` is the start speed in distances per second towards the target (negative: it starts out
 * moving away, so it first slows, turns and comes back). Integrated in 1 ms steps (semi-implicit Euler, stable for any
 * spring this size); it ends when it is within 0.1 % of the target and slower than 1 % of the distance per second, or at
 * `MAX_MS`.
 */
export function simulateSpring(spec: SpringSpec, v0: number, stepMs = 16): SpringRun {
  let x = 0;
  let v = Number.isFinite(v0) ? v0 : 0;
  const samples = [0];
  let t = 0;
  let next = stepMs;
  while (t < MAX_MS) {
    v += (-spec.stiffness * (x - 1) - spec.damping * v) * SUBSTEP_S;
    x += v * SUBSTEP_S;
    t += SUBSTEP_S * 1000;
    if (t + 1e-9 >= next) {
      samples.push(x);
      next += stepMs;
      if (Math.abs(x - 1) < 0.001 && Math.abs(v) < 0.01) break;
    }
  }
  samples[samples.length - 1] = 1;
  return { samples, stepMs, duration: (samples.length - 1) * stepMs };
}

/** The CSS `linear()` easing that plays a run. */
export function linearEasing(run: SpringRun): string {
  return `linear(${run.samples.map((s) => +s.toFixed(4)).join(', ')})`;
}

/** Whether this webview can play `linear()` easings (Chromium 113 and later). */
export function supportsLinearEasing(): boolean {
  return typeof CSS !== 'undefined' && typeof CSS.supports === 'function' && CSS.supports('animation-timing-function', 'linear(0, 1)');
}

/**
 * How fast the pointer was going, from the last few moves: pixels per second over the most recent `windowMs` (older
 * samples are a different gesture: a hand that stopped before it let go is not flicking).
 */
export class Velocity {
  #t: number[] = [];
  #y: number[] = [];
  constructor(private readonly windowMs = 90) {}
  push(t: number, y: number): void {
    this.#t.push(t);
    this.#y.push(y);
    while (this.#t.length > 2 && t - this.#t[0]! > this.windowMs * 2) {
      this.#t.shift();
      this.#y.shift();
    }
  }
  /** Pixels per second (positive: down), or 0 when the pointer has been still for a window or there are too few moves. */
  perSecond(now: number): number {
    const n = this.#t.length;
    if (n < 2 || now - this.#t[n - 1]! > this.windowMs) return 0;
    let i = n - 1;
    while (i > 0 && this.#t[n - 1]! - this.#t[i - 1]! <= this.windowMs) i--;
    const dt = this.#t[n - 1]! - this.#t[i]!;
    return dt > 0 ? ((this.#y[n - 1]! - this.#y[i]!) / dt) * 1000 : 0;
  }
}

/** Past an edge a sheet gives way less and less (a pull of `x` px past it moves `limit` at most). */
export function rubber(x: number, limit: number): number {
  if (x <= 0 || limit <= 0) return 0;
  return limit * (1 - 1 / ((x * 0.55) / limit + 1));
}

/** A release faster than this (px/s) is a flick: it goes the way it was thrown. */
export const FLICK_PX_S = 900;

/**
 * Where a released sheet ends up: the position it would coast to at this speed (`coastMs` of travel) decides which side
 * of the middle (`at`, as a fraction of `size` from the closed end) it lands on. 1 means open (offset 0), 0 closed.
 * `offset` is the distance from the open position, 0 to `size`.
 */
export function settleOpen(offset: number, velocity: number, size: number, at = 0.5, coastMs = 180): boolean {
  if (size <= 0) return true;
  if (Math.abs(velocity) >= FLICK_PX_S) return velocity < 0; // a flick decides by its direction, wherever the sheet is
  const projected = offset + (velocity * coastMs) / 1000;
  return projected < size * at;
}
