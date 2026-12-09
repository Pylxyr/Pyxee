/**
 * What is open over the page, in the order it was opened: sheets, menus, lists. The system's Back (Android) closes the
 * top one first (systemback.svelte.ts), as Escape does for each of them on its own.
 *
 * A component adds itself while it is open: `$effect(() => { if (open) return layers.push(close); })`; the function
 * `push` returns takes it off again (when it closes by any other way, or is destroyed).
 */
import { untrack } from 'svelte';

export interface Layer {
  close: () => void;
}

class Layers {
  #stack = $state.raw<Layer[]>([]);

  /** How many are open. */
  get depth(): number {
    return this.#stack.length;
  }

  /** Called from an effect: the stack is read untracked, so the effect does not run again because it changed it. */
  push(close: () => void): () => void {
    const layer: Layer = { close };
    untrack(() => (this.#stack = [...this.#stack, layer]));
    return () => {
      untrack(() => (this.#stack = this.#stack.filter((l) => l !== layer)));
    };
  }

  /** Closes the one on top. False when nothing is open. */
  closeTop(): boolean {
    const top = this.#stack.at(-1);
    if (!top) return false;
    top.close();
    return true;
  }
}

export const layers = new Layers();
