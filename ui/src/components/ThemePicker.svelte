<script lang="ts">
  import { theme } from '$lib/theme.svelte';
  import { nav } from '$lib/nav.svelte';
  import type { ThemeDef } from '$lib/themes';
  import Button from './Button.svelte';
  import Toggle from './Toggle.svelte';

  const lights = $derived(theme.all.filter((t) => t.scheme === 'light'));
  const darks = $derived(theme.all.filter((t) => t.scheme === 'dark'));
  const active = $derived(theme.selectedId);
  const groups = $derived([
    { label: 'Dark', items: darks },
    { label: 'Light', items: lights },
  ]);

  function swatches(t: ThemeDef): string[] {
    return [t.colors.bg, t.colors.surface2, t.colors.fg, t.colors.accent];
  }
</script>

<!-- With "Color from album art" on, the cover supplies the colours, but the theme picked here still decides light or dark
     (and which one the system picks), so the picker stays usable. -->
<div class="theme-picker">
{#if theme.settings.dynamicColor}
  <p class="setting-hint px-3 pb-1" data-testid="theme-picker-note">
    "Color from album art" is on: the cover sets the colours. The theme you pick here sets whether they sit on a light or a dark base.
  </p>
{/if}
<Toggle
  label="Match system"
  hint="Use one theme when your system is light and another when it is dark."
  checked={theme.settings.followSystem}
  onchange={(on) => theme.update({ followSystem: on })}
/>

{#if theme.settings.followSystem}
  <div class="theme-grid grid gap-3 px-3 pb-2">
    <label class="setting-hint">
      When light
      <select class="field mt-1" aria-label="Light theme" value={theme.settings.lightId} onchange={(e) => theme.update({ lightId: e.currentTarget.value })}>
        {#each lights as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
      </select>
    </label>
    <label class="setting-hint">
      When dark
      <select class="field mt-1" aria-label="Dark theme" value={theme.settings.darkId} onchange={(e) => theme.update({ darkId: e.currentTarget.value })}>
        {#each darks as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
      </select>
    </label>
  </div>
{/if}

<div class="theme-grid grid gap-2 px-2 py-2" role="group" aria-label="Theme">
  {#each groups as g (g.label)}
    {#if g.items.length}<p class="group-title col-span-full !px-1 pt-2">{g.label}</p>{/if}
    {#each g.items as t (t.id)}
      <button class="theme-chip" aria-label={t.name} aria-pressed={active === t.id} title={t.description ?? 'Custom theme'} onclick={() => theme.select(t.id)}>
        <span class="flex shrink-0 overflow-hidden r-full border border-line" aria-hidden="true">
          {#each swatches(t) as c, i (i)}<span class="h-5 w-2.5" style="background:{c}"></span>{/each}
        </span>
        <span class="min-w-0 leading-tight">{t.name}</span>
      </button>
    {/each}
  {/each}
</div>

<div class="flex gap-2 px-2 pb-2">
  <Button variant="primary" onclick={() => nav.openThemeEditor()}>Customize…</Button>
</div>
</div>
