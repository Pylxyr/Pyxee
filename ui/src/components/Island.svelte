<script lang="ts">
  import { untrack } from 'svelte';
  import { nav } from '$lib/nav.svelte';
  import { prefs } from '$lib/prefs.svelte';
  import { DESTINATIONS } from '$lib/destinations';
  import { prefersReducedMotion } from '$lib/motion';
  import { linearEasing, simulateSpring, supportsLinearEasing, Velocity, type SpringSpec } from '$lib/spring';
  import {
    ANCHOR_NAMES, INSET, SCROLL_START, anchorPoint, cornerRadii, hideOffset, islandSize, onScroll, orientation, snapAnchor,
    stepAnchor, type Anchor, type Box, type Point,
  } from '$lib/island';
  import Icon from './Icon.svelte';

  /**
   * The navigation of a narrow window: a floating island over `host` (the page) with the four places. Drag it (from
   * anywhere on it, or its grip) and it snaps to the nearest of five spots, carried by a real spring with the speed it
   * was let go with; its corners take the shape of the page corner it nears. The grip's arrow keys move it too. Scrolling
   * the page down slides it out of the way, scrolling up (or reaching the top or the end, or focusing it) brings it back.
   */
  let { host }: { host: HTMLElement | undefined } = $props();

  /** Brisk, with a small overshoot: the island is light. */
  const ISLAND_SPRING: SpringSpec = { stiffness: 420, damping: 30 };
  /** A press that moves less than this is a click on the place under it. */
  const DRAG_SLOP = 6;

  let el = $state<HTMLElement>();
  let page = $state<Box>({ width: 0, height: 0 });
  const anchor = $derived(prefs.islandAnchor);
  const size = $derived(islandSize(anchor, DESTINATIONS.length));
  const rest = $derived(anchorPoint(anchor, page, size));
  /** Where it is while a hand holds it (null: at its spot). */
  let held = $state<Point | null>(null);
  const at = $derived(held ?? rest);
  const radius = $derived(cornerRadii(at, size, page, pageRadius()));
  let scroll = $state(SCROLL_START);
  const hidden = $derived(scroll.hidden && held === null);
  const away = $derived(hidden ? hideOffset(anchor, size) : { x: 0, y: 0 });
  let said = $state('');

  function pageRadius(): number {
    if (!host || typeof getComputedStyle === 'undefined') return 8;
    return parseFloat(getComputedStyle(host).borderTopLeftRadius) || 8;
  }

  // The page's size: the spots are worked out from it.
  $effect(() => {
    const h = host;
    if (!h) return;
    const measure = () => (page = { width: h.clientWidth, height: h.clientHeight });
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(h);
    return () => ro.disconnect();
  });

  // Scrolling any list of the page (scroll events do not bubble, so they are caught on the way down).
  $effect(() => {
    const h = host;
    if (!h) return;
    const onscroll = (e: Event) => {
      const t = e.target;
      if (!(t instanceof HTMLElement) || t.closest('[data-island]')) return;
      scroll = onScroll(scroll, t.scrollTop, t.scrollHeight - t.clientHeight);
    };
    h.addEventListener('scroll', onscroll, { capture: true, passive: true });
    return () => h.removeEventListener('scroll', onscroll, { capture: true });
  });
  // Tab may focus a button that the browser considers visible beneath the floating navigation.
  $effect(() => {
    const h = host;
    if (!h) return;
    const reveal = (event: FocusEvent) => {
      const target = event.target;
      if (!(target instanceof HTMLElement) || !target.matches(':focus-visible')) return;
      const list = target.closest<HTMLElement>('[data-testid="page-scroll"]');
      if (!list || target === list) return;
      const bounds = list.getBoundingClientRect();
      const row = target.getBoundingClientRect();
      const island = orientation(anchor) === 'row' ? size.height + INSET : 0;
      const notice = document.querySelector('.snack-stack:has(.toast)')?.getBoundingClientRect();
      const room = Math.max(island, notice ? bounds.bottom - notice.top : 0);
      list.style.setProperty('--focus-room', room + 'px');
      const bottom = bounds.bottom - room - 6;
      if (row.bottom > bottom) list.scrollTop += row.bottom - bottom;
      else if (row.top < bounds.top + 6) list.scrollTop -= bounds.top + 6 - row.top;
    };
    h.addEventListener('focusin', reveal);
    return () => h.removeEventListener('focusin', reveal);
  });

  // A new page starts at its top, with the island in view.
  $effect(() => {
    void nav.route;
    untrack(() => (scroll = SCROLL_START));
  });

  // The page keeps room for the island along the edge it lies on, so the last rows can be scrolled clear of it.
  $effect(() => {
    const h = host;
    if (!h) return;
    const o = orientation(anchor);
    h.style.setProperty('--island-room-bottom', o === 'row' ? `${size.height + INSET}px` : '0px');
    h.style.setProperty('--island-room-left', anchor === 'start' ? `${size.width + INSET}px` : '0px');
    h.style.setProperty('--island-room-right', anchor === 'end' ? `${size.width + INSET}px` : '0px');
  });

  // ---- The hand ------------------------------------------------------------------------------------------------------
  let press: { id: number; x: number; y: number; from: Point } | null = null;
  let dragging = false;
  let swallow = false;
  let vx = new Velocity();
  let vy = new Velocity();
  let flight: Animation | null = null;
  const now = () => performance.now();

  /** Where the island is drawn right now (mid-flight included), relative to the page. */
  function current(): Point {
    if (!el || !host) return at;
    const a = el.getBoundingClientRect();
    const p = host.getBoundingClientRect();
    return { x: a.left - p.left, y: a.top - p.top };
  }

  function clamp(p: Point): Point {
    return {
      x: Math.min(Math.max(p.x, 0), Math.max(0, page.width - size.width)),
      y: Math.min(Math.max(p.y, 0), Math.max(0, page.height - size.height)),
    };
  }

  function onpointerdown(e: PointerEvent) {
    if (e.button !== 0 || press) return;
    flight?.cancel();
    flight = null;
    press = { id: e.pointerId, x: e.clientX, y: e.clientY, from: current() };
    vx = new Velocity();
    vy = new Velocity();
  }

  function onpointermove(e: PointerEvent) {
    if (!press || e.pointerId !== press.id) return;
    const dx = e.clientX - press.x;
    const dy = e.clientY - press.y;
    if (!dragging) {
      if (Math.hypot(dx, dy) < DRAG_SLOP) return;
      dragging = true;
      el?.setPointerCapture?.(e.pointerId);
    }
    const t = now();
    vx.push(t, e.clientX);
    vy.push(t, e.clientY);
    held = clamp({ x: press.from.x + dx, y: press.from.y + dy });
  }

  function onpointerup(e: PointerEvent) {
    if (!press || e.pointerId !== press.id) return;
    press = null;
    if (!dragging) return;
    dragging = false;
    swallow = true; // the click that ends a drag is not a click on a place
    const from = held ?? rest;
    const t = now();
    const v = { x: vx.perSecond(t), y: vy.perSecond(t) };
    const target = snapAnchor({ x: from.x + size.width / 2, y: from.y + size.height / 2 }, v, page, (a) => islandSize(a, DESTINATIONS.length));
    land(from, target, v);
  }

  function oncancel() {
    if (!press) return;
    press = null;
    if (dragging) {
      dragging = false;
      land(held ?? rest, anchor, { x: 0, y: 0 });
    }
  }

  /** From `from` to the spot `target`, by the spring carrying the release speed (px/s) towards it. */
  function land(from: Point, target: Anchor, v: Point) {
    if (target !== anchor) {
      prefs.setIslandAnchor(target);
      said = `Navigation moved to the ${ANCHOR_NAMES[target]}`;
    }
    held = null;
    const to = anchorPoint(target, page, islandSize(target, DESTINATIONS.length));
    const dx = to.x - from.x;
    const dy = to.y - from.y;
    const dist = Math.hypot(dx, dy);
    if (!el || dist < 1 || prefersReducedMotion() || typeof el.animate !== 'function' || !supportsLinearEasing()) return;
    // The island is drawn at its spot; it is played from where the hand left it, as an offset that springs to 0.
    const run = simulateSpring(ISLAND_SPRING, (v.x * dx + v.y * dy) / (dist * dist));
    flight = el.animate(
      [{ transform: `translate(${to.x}px, ${to.y}px) translate(${-dx}px, ${-dy}px)` }, { transform: `translate(${to.x}px, ${to.y}px)` }],
      { duration: run.duration, easing: linearEasing(run) },
    );
    const done = () => (flight = null);
    flight.finished.then(done, done);
  }

  function onclickcapture(e: MouseEvent) {
    if (!swallow) return;
    swallow = false;
    e.preventDefault();
    e.stopPropagation();
  }

  function onkeydown(e: KeyboardEvent) {
    const next = stepAnchor(anchor, e.key);
    if (!next) return;
    e.preventDefault();
    land(at, next, { x: 0, y: 0 });
  }
</script>

<nav
  bind:this={el}
  class="island"
  aria-label="Main"
  data-layout="island"
  data-island
  data-anchor={anchor}
  data-orientation={orientation(anchor)}
  data-dragging={held !== null ? '' : undefined}
  data-hidden={hidden ? '' : undefined}
  style:width="{size.width}px"
  style:height="{size.height}px"
  style:transform="translate({at.x}px, {at.y}px)"
  style:translate="{away.x}px {away.y}px"
  style:border-radius="{radius.tl}px {radius.tr}px {radius.br}px {radius.bl}px"
  {onpointerdown}
  {onpointermove}
  {onpointerup}
  onpointercancel={oncancel}
  onlostpointercapture={oncancel}
  onclickcapture={onclickcapture}
>
  <button
    class="island-grip"
    aria-label="Move navigation, now at the {ANCHOR_NAMES[anchor]}. Use the arrow keys, or drag it."
    {onkeydown}
  >
    <Icon name="drag" size={18} />
  </button>
  {#each DESTINATIONS as it (it.route)}
    <button class="island-item" data-toss-dest={it.route === 'queue' ? '' : undefined} aria-current={nav.route === it.route ? 'page' : undefined} onclick={() => nav.go(it.route)}>
      <span class="bar-pill"><Icon name={it.icon} size={22} /></span><span class="island-label">{it.label}</span>
    </button>
  {/each}
  <span class="sr-only" aria-live="polite">{said}</span>
</nav>
