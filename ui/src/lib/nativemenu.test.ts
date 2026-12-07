import { afterEach, describe, expect, it } from 'vitest';
import { guardNativeMenu, wantsNativeMenu } from './nativemenu';

const at = (el: Element, init: MouseEventInit = {}) => {
  const e = new MouseEvent('contextmenu', { bubbles: true, cancelable: true, ...init });
  el.dispatchEvent(e);
  return e;
};

describe("the web view's own right-click menu", () => {
  let stop = () => {};
  afterEach(() => {
    stop();
    document.body.innerHTML = '';
    window.getSelection()?.removeAllRanges();
  });

  it('is kept for text fields, selected text and Shift, and nowhere else', () => {
    document.body.innerHTML = `<div id="d">x</div><input id="t" type="search"><input id="r" type="range"><textarea id="a"></textarea><p contenteditable="true"><b id="c">c</b></p>`;
    const el = (id: string) => document.getElementById(id)!;
    expect(wantsNativeMenu({ target: el('d'), shiftKey: false }, '')).toBe(false);
    expect(wantsNativeMenu({ target: el('t'), shiftKey: false }, '')).toBe(true);
    expect(wantsNativeMenu({ target: el('r'), shiftKey: false }, '')).toBe(false);
    expect(wantsNativeMenu({ target: el('a'), shiftKey: false }, '')).toBe(true);
    expect(wantsNativeMenu({ target: el('c'), shiftKey: false }, '')).toBe(true);
    expect(wantsNativeMenu({ target: el('d'), shiftKey: false }, 'some words')).toBe(true);
    expect(wantsNativeMenu({ target: el('d'), shiftKey: false }, '  ')).toBe(false);
    expect(wantsNativeMenu({ target: el('d'), shiftKey: true }, '')).toBe(true);
  });

  it('is cancelled where Pyxee has no menu of its own, and left to Pyxee where it has one', () => {
    document.body.innerHTML = `<div id="d">x</div><input id="t"><div id="own">song</div>`;
    let opened = 0;
    document.getElementById('own')!.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      opened++;
    });
    stop = guardNativeMenu();
    expect(at(document.getElementById('d')!).defaultPrevented).toBe(true);
    expect(at(document.getElementById('t')!).defaultPrevented).toBe(false);
    expect(at(document.getElementById('d')!, { shiftKey: true }).defaultPrevented).toBe(false);
    expect(at(document.getElementById('own')!).defaultPrevented).toBe(true);
    expect(opened).toBe(1);
    stop();
    expect(at(document.getElementById('d')!).defaultPrevented).toBe(false);
  });
});
