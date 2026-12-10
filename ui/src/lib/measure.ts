/**
 * Reports an element's rendered size as it changes (`use:measure={(w, h) => ...}`). Like `bind:clientWidth`, but it
 * does nothing where there is no ResizeObserver (the test DOM), so a page that only lays itself out better with the size
 * still opens there.
 */
export function measure(node: HTMLElement, report: (width: number, height: number) => void) {
  let cb = report;
  if (typeof ResizeObserver === 'undefined') return { update: (r: typeof report) => (cb = r) };
  const ro = new ResizeObserver(() => cb(node.clientWidth, node.clientHeight));
  ro.observe(node);
  return {
    update: (r: typeof report) => (cb = r),
    destroy: () => ro.disconnect(),
  };
}
