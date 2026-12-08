<script lang="ts">
  import Select from './Select.svelte';
  import { onMount } from 'svelte';
  import { shellSettings } from '$lib/shell.svelte';

  // The list is asked for each time the section opens: a device plugged in meanwhile is there.
  onMount(() => {
    void shellSettings.loadDevices();
  });
  const list = $derived(shellSettings.devices);
  const missing = $derived(!!list?.selected && !list.devices.some((d) => d.id === list.selected));
  const systemDefault = $derived(list?.devices.find((d) => d.isDefault)?.name ?? null);
</script>

{#if list && list.devices.length > 0}
  <div class="setting-hint mt-3 block px-3">
    Output device
    <Select
      class="mt-1"
      label="Output device"
      value={list.selected ?? ''}
      options={[
        { value: '', label: 'Follow the system default', sub: systemDefault ? `Now ${systemDefault}` : undefined },
        ...list.devices.map((d) => ({ value: d.id, label: d.name, sub: d.isDefault ? 'System default' : undefined })),
        ...(missing ? [{ value: list.selected ?? '', label: 'The chosen device', sub: 'Not connected', disabled: true }] : []),
      ]}
      onchange={(v) => void shellSettings.chooseDevice(v || null)}
    />
    <span class="mt-1 block">Pyxee plays on the device chosen here. If it is unplugged, Pyxee plays on the system default until it is back, and moves over by itself when it returns. Which devices you have stays on this computer.</span>
  </div>
{/if}
