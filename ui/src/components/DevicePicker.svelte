<script lang="ts">
  import { shellSettings } from '$lib/shell.svelte';
  import Icon from './Icon.svelte';
  import { layers } from '$lib/layers.svelte';

  // The player bar's output device: a pill with the device's name that opens a small menu of the devices, drawn in the
  // theme like the song menu (a native <select> list is drawn by Windows, in its own grey). The same choice as
  // Settings > Playback > Output device.
  const devices = $derived(shellSettings.devices);
  const missing = $derived(!!devices?.selected && !devices.devices.some((d) => d.id === devices.selected));
  const systemDefault = $derived(devices?.devices.find((d) => d.isDefault)?.name ?? null);
  const name = $derived(
    !devices ? '' : (devices.devices.find((d) => d.id === devices.selected) ?? devices.devices.find((d) => d.isDefault))?.name ?? 'System default',
  );

  let open = $state(false);
  $effect(() => {
    if (open) return layers.push(() => hide());
  });
  let button = $state<HTMLButtonElement>();
  let menu = $state<HTMLElement>();

  const items = () => [...(menu?.querySelectorAll<HTMLElement>('[role="menuitemradio"]:not([aria-disabled="true"])') ?? [])];

  async function show() {
    open = true;
    void shellSettings.loadDevices();
    // The chosen line takes the focus, so the arrows start from it.
    queueMicrotask(() => (menu?.querySelector<HTMLElement>('[aria-checked="true"]') ?? items()[0])?.focus());
  }
  function hide(refocus = true) {
    open = false;
    if (refocus) button?.focus();
  }
  async function choose(id: string | null) {
    hide();
    await shellSettings.chooseDevice(id);
  }
  function onkeydown(e: KeyboardEvent) {
    const list = items();
    const at = list.indexOf(document.activeElement as HTMLElement);
    const go = (i: number) => list[(i + list.length) % list.length]?.focus();
    if (e.key === 'ArrowDown') go(at + 1);
    else if (e.key === 'ArrowUp') go(at - 1);
    else if (e.key === 'Home') go(0);
    else if (e.key === 'End') go(list.length - 1);
    else if (e.key === 'Escape') hide();
    else if (e.key === 'Tab') return hide(false);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
  // A press anywhere else closes it.
  function onpointerdown(e: PointerEvent) {
    if (open && e.target instanceof Node && !menu?.contains(e.target) && !button?.contains(e.target)) hide(false);
  }
</script>

<svelte:document {onpointerdown} />

{#if devices}
  <div class="device-pick">
    <button
      bind:this={button}
      class="deck-device"
      title="Output device: {name}"
      aria-label="Output device: {name}"
      aria-haspopup="menu"
      aria-expanded={open}
      onclick={() => (open ? hide() : void show())}
    >
      <Icon name="speaker" size={16} />
      <span class="deck-device-name">{name}</span>
    </button>
    {#if open}
      <div bind:this={menu} class="device-menu popover bg-solid-2" role="menu" aria-label="Output device" tabindex="-1" {onkeydown}>
        <p class="device-menu-head" aria-hidden="true">Play on</p>
        <button class="device-item" role="menuitemradio" aria-checked={!devices.selected} onclick={() => choose(null)}>
          <Icon name="monitor" size={16} />
          <span class="device-item-text">
            <span class="device-item-name">Automatic</span>
            <span class="device-item-sub">Earphones first, else {systemDefault ?? 'the system default'}</span>
          </span>
          {#if !devices.selected}<Icon name="check" size={16} />{/if}
        </button>
        <div class="ctx-sep" role="separator"></div>
        {#each devices.devices as d (d.id)}
          <button class="device-item" role="menuitemradio" aria-checked={devices.selected === d.id} onclick={() => choose(d.id)}>
            <Icon name="speaker" size={16} />
            <span class="device-item-text">
              <span class="device-item-name" dir="auto">{d.name}</span>
              {#if d.isDefault}<span class="device-item-sub">System default</span>{/if}
            </span>
            {#if devices.selected === d.id}<Icon name="check" size={16} />{/if}
          </button>
        {/each}
        {#if missing}
          <button class="device-item" role="menuitemradio" aria-checked="true" aria-disabled="true" disabled>
            <Icon name="speaker" size={16} />
            <span class="device-item-text"><span class="device-item-name">The chosen device</span><span class="device-item-sub">Not connected</span></span>
            <Icon name="check" size={16} />
          </button>
        {/if}
      </div>
    {/if}
  </div>
{/if}
