<script lang="ts">
  import { wallpaper } from '$lib/wallpaper.svelte';
  import Button from './Button.svelte';

  let input: HTMLInputElement;
  function choose() {
    const file = input.files?.[0];
    input.value = '';
    if (file) void wallpaper.change(file);
  }
</script>

<section class="wall-picker" aria-label="Background image" aria-busy={wallpaper.busy}>
  <div class="flex flex-wrap items-center gap-3">
    {#if wallpaper.src}<img class="wall-sample" src={wallpaper.src} alt="Current background" />{/if}
    <div class="min-w-0 flex-1">
      <h3 class="look-label">Background image</h3>
      <p class="setting-hint">JPEG, PNG or WebP up to 16 MB. Saved only on this device.</p>
    </div>
    <input type="file" aria-label="Background image file" hidden accept="image/jpeg,image/png,image/webp" bind:this={input} onchange={choose} />
    <Button size="sm" disabled={wallpaper.busy} onclick={() => input.click()}>{wallpaper.src ? 'Change image' : 'Choose image'}</Button>
    {#if wallpaper.src}
      <Button size="sm" variant="quiet" disabled={wallpaper.busy} onclick={() => void wallpaper.change(null)}>Remove image</Button>
    {/if}
  </div>
  {#if wallpaper.src}
    <label class="mt-3 flex items-center gap-3">
      Visibility
      <input type="range" class="min-w-0 flex-1" min="5" max="40" aria-label="Background visibility"
        bind:value={wallpaper.visibility} onchange={() => void wallpaper.saveVisibility()} />
      <span class="nums">{wallpaper.visibility}%</span>
    </label>
  {/if}
  {#if wallpaper.error}<p class="setting-hint" role="alert">{wallpaper.error}</p>{/if}
</section>

<style>
  .wall-picker { padding: 16px 12px; border-block: 1px solid var(--rule); }
  .wall-sample { width: 84px; height: 54px; object-fit: cover; border-radius: var(--r-sm); }
  input[type='range'] { accent-color: var(--accent); }
</style>
