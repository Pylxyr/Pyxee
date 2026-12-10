<script lang="ts">
  import { tick, type Snippet } from 'svelte';
  import { layers } from '$lib/layers.svelte';
  import { placePopup, type PopupPoint } from '$lib/popup';

  /**
   * A pop-up menu beside the pointer (or under the button that asked for it): the frame every menu of Pyxee shares (a
   * song's, a playlist's). It is placed inside the window, takes the focus to its first line and gives it back to what
   * opened it, and works from the keyboard as a menu does: the arrows, Home and End move, Escape and Tab close it.
   * A press anywhere else closes it; a right-click elsewhere closes it and goes on to whatever is under the pointer.
   * The lines (`children`) are buttons with `role="menuitem"`.
   */
  let { at, label, opener = null, onclose, testid, head, children }: {
    at: PopupPoint;
    label: string;
    /** What gets the focus back when the menu closes. */
    opener?: HTMLElement | null;
    onclose: () => void;
    testid?: string;
    /** What the menu is of (a cover and a name), above its lines. */
    head?: Snippet;
    children: Snippet;
  } = $props();

  let menu = $state<HTMLElement>();

  $effect(() => layers.push(() => onclose()));

  $effect(() => {
    const restore = opener?.isConnected ? opener : null;
    void tick().then(() => menu?.querySelector<HTMLElement>('[role="menuitem"]:not(:disabled)')?.focus({ preventScroll: true }));
    return () => restore?.focus({ preventScroll: true });
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' || e.key === 'Tab') {
      e.preventDefault();
      e.stopPropagation();
      onclose();
      return;
    }
    const items = [...(menu?.querySelectorAll<HTMLElement>('[role="menuitem"]:not(:disabled)') ?? [])];
    const now = items.indexOf(document.activeElement as HTMLElement);
    const to = e.key === 'ArrowDown' ? now + 1 : e.key === 'ArrowUp' ? now - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : null;
    if (to === null || items.length === 0) return;
    e.preventDefault();
    items[(to + items.length) % items.length]?.focus();
  }

  /** A right-click away from the menu closes it and goes on to whatever was under the pointer (another row's menu). */
  async function scrimContext(e: MouseEvent) {
    e.preventDefault();
    const { clientX, clientY } = e;
    onclose();
    await tick();
    document.elementFromPoint(clientX, clientY)?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX, clientY }));
  }
</script>

<div class="ctx-scrim" role="presentation" data-testid={testid ? `${testid}-scrim` : undefined} onpointerdown={() => onclose()} oncontextmenu={scrimContext}></div>
<!-- svelte-ignore a11y_interactive_supports_focus -->
<div bind:this={menu} class="ctx popover bg-solid-2" role="menu" aria-label={label} data-testid={testid} {onkeydown} use:placePopup={at}>
  {#if head}<div class="ctx-head" role="presentation">{@render head()}</div>{/if}
  {@render children()}
</div>
