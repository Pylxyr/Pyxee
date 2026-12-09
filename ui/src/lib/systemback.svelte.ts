import type { Backend } from './backend';
import { layers } from './layers.svelte';
import { nav, PLACES } from './nav.svelte';
import { prefersReducedMotion } from './motion';
import { endPeek, peekBack } from './sheet';

/**
 * Android's Back (the edge swipe or the button). The page takes it only while it has something to go back to, and tells
 * the system so (`setBackEnabled`); otherwise the system plays its own animation back to the home screen and the music
 * plays on. What Back does, in order:
 * - closes what is open over the page (a sheet, a menu, a list: layers.svelte.ts),
 * - closes Now Playing,
 * - from something opened (a playlist, an artist, results), goes to the page before,
 * - from Explore, Library or Queue, goes Home,
 * - from Home, it is the system's: the app goes to the background and the music plays on.
 * While the swipe is held (predictive back) the page previews it: Now Playing goes a little way down, the page slides a
 * little toward the swipe and shrinks. Let go, it happens from there; cancelled, everything settles back. The events come
 * from PyxeePlugin.kt as `pyxee-back` on the window.
 */
export type BackTarget = 'layer' | 'now-playing' | 'page' | 'home';

export interface BackDetail {
  phase: 'start' | 'progress' | 'cancel' | 'back';
  progress: number;
  edge: 'left' | 'right' | 'none';
}

export const BACK_EVENT = 'pyxee-back';

/** What Back would close now, or null when the page has nothing to go back to. */
export function backTarget(): BackTarget | null {
  if (layers.depth > 0) return 'layer';
  if (nav.nowPlayingOpen) return 'now-playing';
  if (nav.queueDrawer) return 'layer';
  // The four places are where the bottom bar goes: Back does not walk through every one visited, it goes Home, and
  // from Home it leaves (as the phone's own apps do).
  if (PLACES.includes(nav.route)) return nav.route === 'home' ? null : 'home';
  if (nav.canBack) return 'page';
  return null;
}

/** How far the page moves toward the swipe and how much it shrinks at the end of the gesture (Android's guidance). */
export const PAGE_SHIFT_PX = 28;
export const PAGE_SCALE = 0.06;
export const PAGE_RADIUS_PX = 24;

const host = () => document.querySelector<HTMLElement>('.page-host');

export function pageFrame(progress: number, edge: BackDetail['edge']): Keyframe {
  const p = Math.min(1, Math.max(0, progress));
  const dir = edge === 'right' ? -1 : 1;
  return {
    transform: `translateX(${(dir * PAGE_SHIFT_PX * p).toFixed(2)}px) scale(${(1 - PAGE_SCALE * p).toFixed(4)})`,
    borderRadius: `${(PAGE_RADIUS_PX * p).toFixed(1)}px`,
  };
}

function clearPage(el: HTMLElement | null) {
  if (!el) return;
  el.style.transform = '';
  el.style.borderRadius = '';
  el.style.overflow = '';
  el.style.willChange = '';
}

class SystemBack {
  /** What the gesture under way is previewing. */
  #target: BackTarget | null = null;
  #progress = 0;
  #edge: BackDetail['edge'] = 'none';

  handle(d: BackDetail): void {
    switch (d.phase) {
      case 'start':
        this.#target = backTarget();
        this.#edge = d.edge;
        this.#follow(d.progress);
        break;
      case 'progress':
        if (this.#target === null) this.#target = backTarget();
        this.#follow(d.progress);
        break;
      case 'cancel':
        this.#cancel();
        break;
      case 'back':
        this.#commit();
        break;
    }
  }

  #follow(progress: number) {
    this.#progress = progress;
    if (prefersReducedMotion()) return;
    if (this.#target === 'now-playing') {
      if (!peekBack(progress)) this.#target = backTarget();
    } else if (this.#target === 'page' || this.#target === 'home') {
      const el = host();
      if (!el) return;
      const f = pageFrame(progress, this.#edge);
      el.style.willChange = 'transform';
      el.style.overflow = 'hidden';
      el.style.transform = String(f.transform);
      el.style.borderRadius = String(f.borderRadius);
    }
  }

  #cancel() {
    const target = this.#target;
    const from = this.#progress;
    this.#target = null;
    this.#progress = 0;
    if (target === 'now-playing') void endPeek(false);
    else if (target === 'page' || target === 'home') {
      const el = host();
      if (!el) return;
      if (typeof el.animate !== 'function' || prefersReducedMotion()) return clearPage(el);
      const a = el.animate([pageFrame(from, this.#edge), pageFrame(0, this.#edge)], { duration: 220, easing: 'cubic-bezier(0.2, 0, 0, 1)' });
      const done = () => clearPage(el);
      void a.finished.then(done, done);
    }
  }

  #commit() {
    const target = this.#target ?? backTarget();
    this.#target = null;
    this.#progress = 0;
    switch (target) {
      case 'layer':
        if (!layers.closeTop()) nav.queueDrawer = false;
        break;
      case 'now-playing':
        void endPeek(true);
        break;
      case 'home': {
        const el = host();
        nav.go('home', () => clearPage(el));
        break;
      }
      case 'page': {
        const el = host();
        // The transition takes its picture of the page as the gesture left it; the preview is cleared as the page
        // before is drawn.
        nav.back(() => clearPage(el));
        break;
      }
      default:
        break;
    }
  }
}

export const systemBack = new SystemBack();

/**
 * Listens for the system's Back and keeps the system told whether the page wants it. Android only (App.svelte); returns
 * the function that stops both.
 */
export function watchSystemBack(backend: Pick<Backend, 'setBackEnabled'>): () => void {
  const onBack = (e: Event) => systemBack.handle((e as CustomEvent<BackDetail>).detail);
  window.addEventListener(BACK_EVENT, onBack);
  let sent: boolean | null = null;
  const stop = $effect.root(() => {
    $effect(() => {
      const wanted = backTarget() !== null;
      if (wanted === sent) return;
      sent = wanted;
      void backend.setBackEnabled(wanted).catch(() => (sent = null));
    });
  });
  return () => {
    window.removeEventListener(BACK_EVENT, onBack);
    stop();
  };
}
