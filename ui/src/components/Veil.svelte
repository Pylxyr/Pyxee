<script lang="ts">
  import { particles, parted, scattered, type Particle } from '$lib/veil';
  import { prefersReducedMotion } from '$lib/motion';

  /**
   * The spoiler veil: a field of fine dots over something hidden (a song still to come in the Queue). The dots part
   * around the pointer as it moves over them (one draw per pointer event, none while it is still) and, when pressed,
   * drift out from where it was pressed and fade (one short run of frames), then `onreveal` shows what was under it.
   * Under reduced motion it reveals at once. `hint` is the visible text; `detail` is added for screen readers.
   */
  let { seed, hint, detail, onreveal }: { seed: string; hint: string; detail: string; onreveal: () => void } = $props();

  const REVEAL_MS = 520;
  let el = $state<HTMLButtonElement>();
  let canvas = $state<HTMLCanvasElement>();
  let field: Particle[] = [];
  let w = 0;
  let h = 0;
  let pointer: { x: number; y: number } | null = null;
  let frame = 0;
  let revealing = false;

  function draw(at?: (d: Particle) => { x: number; y: number; a: number }) {
    const ctx = canvas?.getContext('2d');
    if (!ctx || !el) return;
    const dpr = window.devicePixelRatio || 1;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    ctx.fillStyle = getComputedStyle(el).color;
    for (const d of field) {
      const p = at ? at(d) : { ...parted(d, pointer), a: d.a };
      if (p.a <= 0) continue;
      ctx.globalAlpha = p.a;
      ctx.beginPath();
      ctx.arc(p.x, p.y, d.r, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.globalAlpha = 1;
  }

  function size() {
    if (!el || !canvas) return;
    const r = el.getBoundingClientRect();
    if (r.width === w && r.height === h && field.length > 0) return;
    w = r.width;
    h = r.height;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.max(1, Math.round(w * dpr));
    canvas.height = Math.max(1, Math.round(h * dpr));
    field = particles(seed, w, h);
    draw();
  }

  $effect(() => {
    if (!el || !canvas) return;
    size();
    const watch = typeof ResizeObserver === 'function' ? new ResizeObserver(size) : null;
    watch?.observe(el);
    return () => {
      watch?.disconnect();
      if (frame) cancelAnimationFrame(frame);
    };
  });

  function move(e: PointerEvent) {
    if (revealing || !el) return;
    const r = el.getBoundingClientRect();
    pointer = { x: e.clientX - r.left, y: e.clientY - r.top };
    if (!frame && typeof requestAnimationFrame === 'function') {
      frame = requestAnimationFrame(() => {
        frame = 0;
        draw();
      });
    }
  }
  function leave() {
    pointer = null;
    if (!revealing) draw();
  }

  function reveal(e: MouseEvent) {
    if (revealing) return;
    revealing = true;
    if (frame) cancelAnimationFrame(frame);
    frame = 0;
    if (prefersReducedMotion() || !canvas?.getContext('2d') || typeof requestAnimationFrame !== 'function' || !el) {
      onreveal();
      return;
    }
    const r = el.getBoundingClientRect();
    // A keyboard press has no point: the dots leave from the middle.
    const from = e.detail > 0 ? { x: e.clientX - r.left, y: e.clientY - r.top } : { x: w / 2, y: h / 2 };
    const start = performance.now();
    const step = (now: number) => {
      const t = Math.min(1, (now - start) / REVEAL_MS);
      draw((d) => scattered(d, from, t));
      if (t < 1) frame = requestAnimationFrame(step);
      else {
        frame = 0;
        onreveal();
      }
    };
    frame = requestAnimationFrame(step);
  }
</script>

<button bind:this={el} class="veil" onclick={reveal} onpointermove={move} onpointerleave={leave}>
  <canvas bind:this={canvas} aria-hidden="true"></canvas>
  <span class="veil-hint">{hint}<span class="sr-only">{detail}</span></span>
</button>

<style>
  .veil {
    position: relative;
    display: flex;
    flex: 1;
    align-items: center;
    justify-content: center;
    min-width: 0;
    min-height: 48px;
    align-self: stretch;
    overflow: hidden;
    border-radius: var(--r-sm);
    background: color-mix(in srgb, var(--fg) 5%, transparent);
    color: var(--fg);
  }
  .veil:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }
  .veil-hint {
    position: relative;
    padding: 2px 10px;
    border-radius: 999px;
    background: var(--layer);
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
  }
</style>
