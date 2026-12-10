/** Where a pop-up menu is asked for: at the pointer (`start`) or under a button, lined up with its right edge (`end`). */
export interface PopupPoint {
  x: number;
  y: number;
  align: 'start' | 'end';
}

/** Puts a pop-up menu where it was asked for, kept inside the window, before it is first drawn (a Svelte action). */
export function placePopup(node: HTMLElement, at: PopupPoint) {
  const gap = 8;
  const w = node.offsetWidth;
  const h = node.offsetHeight;
  let left = at.align === 'end' ? at.x - w : at.x;
  let top = at.y;
  if (left + w > innerWidth - gap) left = innerWidth - gap - w;
  if (top + h > innerHeight - gap) top = at.align === 'end' ? Math.max(gap, at.y - h - 40) : Math.max(gap, innerHeight - gap - h);
  node.style.left = `${Math.max(gap, left)}px`;
  node.style.top = `${Math.max(gap, top)}px`;
  node.dataset.placed = '';
}
