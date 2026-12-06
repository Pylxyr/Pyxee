/**
 * Where a song was started from. A press on a row, a tile or a card that carries a cover is remembered for a moment; if
 * the player then shows that song, its cover on the bar is the same picture as the one that was pressed, and the browser
 * can carry one into the other (a view transition: `crossfadeCover` in motion.ts) instead of cutting.
 *
 * Only a press is noted (one capture listener, nothing runs while idle), and only the element, not what it shows.
 */

/** How long a press stays the likely cause of a new song (a song is asked for, found and started within this). */
const MAX_AGE_MS = 2500;

let pressed: { el: HTMLElement; at: number } | null = null;
let installed = false;

const now = () => (typeof performance !== 'undefined' ? performance.now() : Date.now());

/** The cover inside whatever was pressed, when the press was on a control that holds one (a row's play button, a tile). */
export function coverUnder(target: EventTarget | null): HTMLElement | null {
  if (!(target instanceof Element)) return null;
  const control = target.closest('button, [role="button"], a, li, [data-cover-from]');
  const cover = control?.querySelector<HTMLElement>('[data-cover]') ?? null;
  // The bar's and Now Playing's own covers are where it goes, not where it comes from.
  return cover && !cover.closest('[data-np-source], [data-np-sheet], .dock, .deck') ? cover : null;
}

export function watchCoverOrigin(): void {
  if (installed || typeof document === 'undefined') return;
  installed = true;
  document.addEventListener(
    'pointerdown',
    (e) => {
      const el = coverUnder(e.target);
      pressed = el ? { el, at: now() } : null;
    },
    true,
  );
}

/** Test seam. */
export function noteCoverOrigin(el: HTMLElement | null): void {
  pressed = el ? { el, at: now() } : null;
}

/**
 * The cover that started the song now showing, if a recent press holds one that is still in the page and on screen
 * (a picture that scrolled away or was removed is nothing to fly from). Taken once: the next song has no origin.
 */
export function takeCoverOrigin(): HTMLElement | null {
  const p = pressed;
  pressed = null;
  if (!p || now() - p.at > MAX_AGE_MS || !p.el.isConnected) return null;
  const r = p.el.getBoundingClientRect();
  const inView = r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth;
  return inView && !p.el.closest('[inert]') ? p.el : null;
}
