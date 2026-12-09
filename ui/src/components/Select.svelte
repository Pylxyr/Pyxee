<script lang="ts" module>
  export type SelectOption = { value: string; label: string; sub?: string; disabled?: boolean };
  let next = 0;
</script>

<script lang="ts">
  import Icon from './Icon.svelte';
  import { layers } from '$lib/layers.svelte';

  /**
   * A drop-down drawn in the theme, in place of a native <select> (whose list Windows draws in its own grey). It is the
   * select-only combobox of the ARIA patterns: the button keeps the focus and names the choice, the list shows the
   * options, and the arrows, Home, End, Page Up/Down, typing a name, Enter, Space and Escape work as on a <select>.
   */
  let {
    label,
    value,
    options,
    onchange,
    disabled = false,
    placeholder = '',
    class: klass = '',
  }: {
    label: string;
    value: string;
    options: SelectOption[];
    onchange: (value: string) => void;
    disabled?: boolean;
    placeholder?: string;
    class?: string;
  } = $props();

  const id = `select-${++next}`;
  const current = $derived(options.find((o) => o.value === value) ?? null);
  let open = $state(false);
  $effect(() => {
    if (open) return layers.push(() => hide());
  });
  let active = $state(-1);
  let button = $state<HTMLButtonElement>();
  let list = $state<HTMLElement>();

  const enabled = (i: number) => i >= 0 && i < options.length && !options[i]!.disabled;
  /** The nearest option that can be chosen from `from`, going by `step`; `from` itself when it can. */
  function reach(from: number, step: 1 | -1): number {
    for (let i = from; i >= 0 && i < options.length; i += step) if (enabled(i)) return i;
    return active;
  }

  function show() {
    if (disabled || options.length === 0) return;
    const at = options.findIndex((o) => o.value === value);
    active = enabled(at) ? at : reach(0, 1);
    open = true;
  }
  function hide() {
    open = false;
    typed = '';
  }
  function pick(i: number) {
    if (!enabled(i)) return;
    hide();
    button?.focus();
    if (options[i]!.value !== value) onchange(options[i]!.value);
  }

  // Typing the start of a name goes to it, as in a <select> (the letters typed within a second count together).
  let typed = '';
  let typedAt = 0;
  function seek(ch: string) {
    const now = Date.now();
    typed = now - typedAt > 1000 ? ch : typed + ch;
    typedAt = now;
    const want = typed.toLowerCase();
    const start = want.length === 1 ? active + 1 : active;
    for (let k = 0; k < options.length; k++) {
      const i = (start + k) % options.length;
      if (enabled(i) && options[i]!.label.toLowerCase().startsWith(want)) return i;
    }
    return -1;
  }

  function onkeydown(e: KeyboardEvent) {
    const k = e.key;
    if (!open) {
      if (k === 'ArrowDown' || k === 'ArrowUp' || k === 'Enter' || k === ' ') show();
      else if (k.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey && k !== ' ') {
        // Closed, a letter chooses the option it names, like a <select>.
        active = options.findIndex((o) => o.value === value);
        const i = seek(k);
        if (i >= 0 && options[i]!.value !== value) onchange(options[i]!.value);
      } else return;
    } else if (k === 'ArrowDown') active = e.altKey ? active : reach(active + 1, 1);
    else if (k === 'ArrowUp') {
      if (e.altKey) pick(active);
      else active = reach(active - 1, -1);
    } else if (k === 'Home') active = reach(0, 1);
    else if (k === 'End') active = reach(options.length - 1, -1);
    else if (k === 'PageDown') active = reach(Math.min(options.length - 1, active + 10), 1);
    else if (k === 'PageUp') active = reach(Math.max(0, active - 10), -1);
    else if (k === 'Enter' || k === ' ') pick(active);
    else if (k === 'Escape') hide();
    else if (k === 'Tab') return hide();
    else if (k.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      const i = seek(k);
      if (i >= 0) active = i;
    } else return;
    // The keys are the list's: Escape does not close the sheet behind it, the arrows do not scroll the page.
    e.preventDefault();
    e.stopPropagation();
  }

  // The option the keys are on stays in view.
  $effect(() => {
    if (open && active >= 0) list?.querySelector<HTMLElement>(`#${id}-${active}`)?.scrollIntoView?.({ block: 'nearest' });
  });

  // While open, a press elsewhere, a resize or the window losing the focus closes the list.
  $effect(() => {
    if (!open) return;
    const away = (e: Event) => {
      if (e.target instanceof Node && (list?.contains(e.target) || button?.contains(e.target))) return;
      hide();
    };
    const close = () => hide();
    // A scroll of what is under it (the focus bringing the button into view, the wheel) moves the list along with it.
    const follow = (e: Event) => {
      if (!list || (e.target instanceof Node && list.contains(e.target))) return;
      const r = button?.getBoundingClientRect();
      if (!r || r.bottom < 0 || r.top > innerHeight) hide();
      else place(list);
    };
    document.addEventListener('pointerdown', away, true);
    document.addEventListener('scroll', follow, true);
    window.addEventListener('resize', close);
    window.addEventListener('blur', close);
    return () => {
      document.removeEventListener('pointerdown', away, true);
      document.removeEventListener('scroll', follow, true);
      window.removeEventListener('resize', close);
      window.removeEventListener('blur', close);
    };
  });

  /** Puts the list under the button, or over it when there is more room above. */
  function place(node: HTMLElement) {
    if (!button) return;
    const r = button.getBoundingClientRect();
    const gap = 4;
    const edge = 8;
    node.style.minWidth = `${r.width}px`;
    const below = innerHeight - r.bottom - gap - edge;
    const above = r.top - gap - edge;
    const h = node.scrollHeight;
    const down = h <= below || below >= above;
    const room = Math.max(120, Math.min(320, down ? below : above));
    node.style.maxHeight = `${room}px`;
    const top = down ? r.bottom + gap : Math.max(edge, r.top - gap - Math.min(h, room));
    const left = Math.max(edge, Math.min(r.left, innerWidth - edge - node.offsetWidth));
    // A page that came in with a transform (its entry animation) is what "fixed" is measured from, not the window: an
    // empty probe at 0,0 beside the list says where that is (the list itself is moving while it fades in).
    const probe = document.createElement('div');
    probe.style.cssText = 'position:fixed;top:0;left:0;width:0;height:0;visibility:hidden';
    node.after(probe);
    const origin = probe.getBoundingClientRect();
    probe.remove();
    node.style.top = `${top - origin.top}px`;
    node.style.left = `${left - origin.left}px`;
  }
</script>

<button
  bind:this={button}
  type="button"
  role="combobox"
  class="field select {klass}"
  aria-label={label}
  aria-haspopup="listbox"
  aria-expanded={open}
  aria-controls={open ? `${id}-list` : undefined}
  aria-activedescendant={open && active >= 0 ? `${id}-${active}` : undefined}
  {disabled}
  onclick={() => (open ? hide() : show())}
  {onkeydown}
>
  <span class="select-value" dir="auto">{current?.label ?? placeholder}</span>
  <span class="select-arrow" aria-hidden="true"><Icon name="chevron" size={14} /></span>
</button>
{#if open}
  <ul bind:this={list} id="{id}-list" class="select-list popover bg-solid-2" role="listbox" aria-label={label} use:place>
    {#each options as o, i (o.value + i)}
      <!-- The keys are handled on the button, which keeps the focus; a press here must not take it away. -->
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <li
        id="{id}-{i}"
        class="select-option"
        role="option"
        tabindex="-1"
        aria-selected={o.value === value}
        aria-disabled={o.disabled || undefined}
        data-active={i === active ? '' : undefined}
        onpointerdown={(e) => e.preventDefault()}
        onpointermove={() => enabled(i) && (active = i)}
        onclick={() => pick(i)}
      >
        <span class="select-option-text">
          <span class="select-option-label" dir="auto">{o.label}</span>
          {#if o.sub}<span class="select-option-sub">{o.sub}</span>{/if}
        </span>
        {#if o.value === value}<Icon name="check" size={16} />{/if}
      </li>
    {/each}
  </ul>
{/if}
