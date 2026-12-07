/**
 * The web view's own right-click menu (Back, Refresh, Save as, Print, Inspect) belongs to a web page, not to a music
 * player: Refresh would reload the whole window. Where Pyxee has a menu of its own (a song, a playlist...) its handler
 * opens it and cancels the event first; everywhere else the guard below cancels it, except where the native menu is the
 * useful one: a text field (cut, copy, paste) and text the listener has selected (copy). Shift+right-click still opens
 * it, for developers.
 */
export function wantsNativeMenu(e: Pick<MouseEvent, 'target' | 'shiftKey'>, selection: string): boolean {
  if (e.shiftKey) return true;
  const el = e.target instanceof Element ? e.target : null;
  if (el?.closest('textarea, [contenteditable=""], [contenteditable="true"], [contenteditable="plaintext-only"]')) return true;
  const input = el?.closest('input');
  if (input && !['range', 'checkbox', 'radio', 'button', 'submit', 'reset', 'color', 'file', 'image'].includes(input.type)) return true;
  return selection.trim() !== '';
}

/** Cancels the web view's menu wherever Pyxee has none of its own and the native one would not help (see above). */
export function guardNativeMenu(target: Window = window): () => void {
  const guard = (e: MouseEvent) => {
    if (e.defaultPrevented) return;
    if (!wantsNativeMenu(e, target.getSelection()?.toString() ?? '')) e.preventDefault();
  };
  target.addEventListener('contextmenu', guard);
  return () => target.removeEventListener('contextmenu', guard);
}
