import { describe, expect, it } from 'vitest';
import {
  ANCHORS, HIDE_AFTER, INSET, MORPH_RANGE, SCROLL_START, SHOW_AFTER, anchorPoint, cornerRadii, hideOffset, isAnchor, islandSize,
  onScroll, orientation, snapAnchor, stepAnchor, type Anchor,
} from './island';

const page = { width: 400, height: 700 };
const sizeOf = (a: Anchor) => islandSize(a);

describe('navigation island', () => {
  it('lies along the bottom as a row and stands at a side as a column', () => {
    expect(ANCHORS.map(orientation)).toEqual(['row', 'row', 'row', 'column', 'column']);
    const row = islandSize('bottom');
    const col = islandSize('start');
    expect(row.width).toBeGreaterThan(row.height);
    expect(col.height).toBeGreaterThan(col.width);
    expect(isAnchor('bottom-end')).toBe(true);
    expect(isAnchor('top')).toBe(false);
    expect(isAnchor(null)).toBe(false);
  });

  it('every spot keeps the inset from the page edges it is near', () => {
    const s = islandSize('bottom');
    expect(anchorPoint('bottom-start', page, s)).toEqual({ x: INSET, y: page.height - s.height - INSET });
    expect(anchorPoint('bottom', page, s).x).toBeCloseTo((page.width - s.width) / 2);
    expect(anchorPoint('bottom-end', page, s).x).toBe(page.width - s.width - INSET);
    const c = islandSize('end');
    expect(anchorPoint('end', page, c)).toEqual({ x: page.width - c.width - INSET, y: (page.height - c.height) / 2 });
  });

  it('a slow release snaps to the nearest spot; a throw goes where it points', () => {
    const still = { x: 0, y: 0 };
    expect(snapAnchor({ x: 60, y: 660 }, still, page, sizeOf)).toBe('bottom-start');
    expect(snapAnchor({ x: 200, y: 650 }, still, page, sizeOf)).toBe('bottom');
    expect(snapAnchor({ x: 380, y: 340 }, still, page, sizeOf)).toBe('end');
    // Let go in the middle of the bottom, thrown hard to the right: it lands bottom right.
    expect(snapAnchor({ x: 200, y: 650 }, { x: 1600, y: 0 }, page, sizeOf)).toBe('bottom-end');
    // Thrown up from the bottom left, it goes to the left side.
    expect(snapAnchor({ x: 60, y: 600 }, { x: 0, y: -2600 }, page, sizeOf)).toBe('start');
  });

  it('the arrow keys walk the spots, and say nothing where there is nowhere to go', () => {
    expect(stepAnchor('bottom', 'ArrowLeft')).toBe('bottom-start');
    expect(stepAnchor('bottom', 'ArrowRight')).toBe('bottom-end');
    expect(stepAnchor('bottom-start', 'ArrowUp')).toBe('start');
    expect(stepAnchor('start', 'ArrowDown')).toBe('bottom-start');
    expect(stepAnchor('start', 'ArrowRight')).toBe('end');
    expect(stepAnchor('bottom', 'ArrowUp')).toBeNull();
    expect(stepAnchor('bottom-start', 'ArrowLeft')).toBeNull();
    expect(stepAnchor('bottom', 'Enter')).toBeNull();
  });

  it('is a pill away from the corners, and a corner near a page corner tightens towards its concentric radius', () => {
    const s = islandSize('bottom');
    const pill = s.height / 2;
    const middle = anchorPoint('bottom', page, s);
    expect(cornerRadii({ x: middle.x, y: 300 }, s, page, 24)).toEqual({ tl: pill, tr: pill, br: pill, bl: pill });
    // Tucked into the bottom-left corner: that corner is concentric with the page's (24 - 12 = 12), the rest stay round.
    const tucked = cornerRadii(anchorPoint('bottom-start', page, s), s, page, 24);
    expect(tucked.bl).toBeLessThan(pill);
    expect(tucked.bl).toBeGreaterThanOrEqual(12);
    expect([tucked.tl, tucked.tr, tucked.br]).toEqual([pill, pill, pill]);
    // The nearer, the tighter: the change is continuous with the distance.
    const farther = cornerRadii({ x: INSET + MORPH_RANGE / 2, y: page.height - s.height - INSET }, s, page, 24);
    expect(farther.bl).toBeGreaterThan(tucked.bl);
    expect(farther.bl).toBeLessThan(pill);
    // A corner never goes under the floor, even pressed into a square page corner.
    expect(cornerRadii({ x: 0, y: page.height - s.height }, s, page, 0).bl).toBe(8);
  });

  it('hides off the edge it lies along', () => {
    const row = islandSize('bottom');
    expect(hideOffset('bottom', row).y).toBeGreaterThan(row.height + INSET);
    expect(hideOffset('bottom', row).x).toBe(0);
    const col = islandSize('start');
    expect(hideOffset('start', col).x).toBeLessThan(-(col.width + INSET));
    expect(hideOffset('end', col).x).toBeGreaterThan(col.width + INSET);
  });

  it('scrolling down a while hides it, scrolling up a little shows it, and the top or the end always show it', () => {
    const max = 2000;
    let s = SCROLL_START;
    s = onScroll(s, 20, max);
    s = onScroll(s, HIDE_AFTER - 10, max);
    expect(s.hidden).toBe(false); // not far enough yet
    s = onScroll(s, HIDE_AFTER + 5, max);
    expect(s.hidden).toBe(true);
    s = onScroll(s, 400, max);
    expect(s.hidden).toBe(true);
    s = onScroll(s, 400 - SHOW_AFTER + 4, max);
    expect(s.hidden).toBe(true); // a small jitter up does not bring it back
    s = onScroll(s, 400 - SHOW_AFTER - 2, max);
    expect(s.hidden).toBe(false);
    s = onScroll(s, 1200, max);
    expect(s.hidden).toBe(true);
    expect(onScroll(s, max - 4, max).hidden).toBe(false); // the end
    expect(onScroll(s, 2, max).hidden).toBe(false); // the top
  });
});
