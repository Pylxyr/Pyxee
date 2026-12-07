import { afterEach, describe, expect, it, vi } from 'vitest';
import { needle, needleRect } from './needle';

function box(el: HTMLElement, x: number, y: number, w: number, h: number) {
  Object.defineProperties(el, {
    offsetLeft: { value: x, configurable: true },
    offsetTop: { value: y, configurable: true },
    offsetWidth: { value: w, configurable: true },
    offsetHeight: { value: h, configurable: true },
  });
}

function row() {
  const node = document.createElement('div');
  const a = document.createElement('button');
  const b = document.createElement('button');
  a.setAttribute('aria-pressed', 'true');
  b.setAttribute('aria-pressed', 'false');
  box(a, 0, 0, 60, 32);
  box(b, 70, 0, 90, 32);
  node.append(a, b);
  document.body.append(node);
  return { node, a, b };
}

afterEach(() => {
  document.body.innerHTML = '';
  vi.restoreAllMocks();
});

describe('needle', () => {
  it('covers the chosen item, or sits as a bar along its bottom', () => {
    const { a } = row();
    expect(needleRect(a)).toEqual({ x: 0, y: 0, w: 60, h: 32 });
    expect(needleRect(a, 2)).toEqual({ x: 0, y: 30, w: 60, h: 2 });
  });

  it('is placed at once, marks the row, and springs (one-shot) to a new choice', () => {
    const { node, a, b } = row();
    const animate = vi.fn(() => ({ finished: Promise.resolve() }) as unknown as Animation);
    HTMLElement.prototype.animate = animate;
    vi.spyOn(CSS, 'supports').mockReturnValue(true);
    const action = needle(node, { key: 'a' });
    const mark = node.querySelector<HTMLElement>('.needle')!;
    expect(mark.getAttribute('aria-hidden')).toBe('true');
    expect(node.hasAttribute('data-needle')).toBe(true);
    expect(mark.style.transform).toMatch(/^translate\(0px/);
    expect(animate).not.toHaveBeenCalled(); // the first placing has no motion

    a.setAttribute('aria-pressed', 'false');
    b.setAttribute('aria-pressed', 'true');
    action.update({ key: 'b' });
    expect(mark.style.transform).toMatch(/^translate\(70px/);
    expect(mark.style.width).toBe('90px');
    expect(animate).toHaveBeenCalledTimes(1);
    const [frames, timing] = animate.mock.calls[0] as unknown as [Keyframe[], KeyframeAnimationOptions];
    expect(frames[0]!.transform).toBe('translate(0px, 0px)');
    expect(frames[1]!.transform).toBe('translate(70px, 0px)');
    expect(String(timing.easing)).toMatch(/^linear\(/);
    expect(timing.iterations ?? 1).toBe(1);

    action.destroy();
    expect(node.querySelector('.needle')).toBeNull();
    expect(node.hasAttribute('data-needle')).toBe(false);
  });

  it('jumps without motion when reduced motion is asked for, and leaves the row unmarked with nothing chosen', () => {
    const { node, a, b } = row();
    const animate = vi.fn();
    HTMLElement.prototype.animate = animate as unknown as typeof HTMLElement.prototype.animate;
    vi.spyOn(window, 'matchMedia').mockReturnValue({ matches: true } as MediaQueryList);
    const action = needle(node, { key: 'a' });
    a.setAttribute('aria-pressed', 'false');
    b.setAttribute('aria-pressed', 'true');
    action.update({ key: 'b' });
    expect(animate).not.toHaveBeenCalled();
    b.setAttribute('aria-pressed', 'false');
    action.update({ key: null });
    expect(node.hasAttribute('data-needle')).toBe(false);
  });
});
