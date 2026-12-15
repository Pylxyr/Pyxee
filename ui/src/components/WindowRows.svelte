<script lang="ts" generics="T extends { key: string }">
  import type { Snippet } from 'svelte';

  let { rows, children }: { rows: T[]; children: Snippet<[T]> } = $props();
  const height = 60;
  const buffer = 8;
  let spacer = $state<HTMLLIElement>();
  let start = $state(0);
  let end = $state(32);
  const large = $derived(rows.length > 160);
  const first = $derived(large ? Math.min(start, Math.max(0, rows.length - 32)) : 0);
  const last = $derived(large ? Math.min(rows.length, Math.max(first + 32, end)) : rows.length);

  $effect(() => {
    const marker = spacer;
    const host = marker?.closest<HTMLElement>('[data-scroll]');
    if (!host || !marker) return;
    const length = rows.length;
    // The spacer's top stays put when its height changes. Read only on scroll or resize.
    const measure = () => {
      const offset = host.getBoundingClientRect().top - marker.getBoundingClientRect().top;
      const top = Math.max(0, Math.floor(offset / height));
      start = Math.min(Math.max(0, length - 32), Math.max(0, top - buffer));
      end = top + Math.ceil(host.clientHeight / height) + buffer + 1;
    };
    measure();
    host.addEventListener('scroll', measure, { passive: true });
    const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure);
    observer?.observe(host);
    return () => {
      observer?.disconnect();
      host.removeEventListener('scroll', measure);
    };
  });
</script>

{#if large}
  <li class="window-start" aria-hidden="true" bind:this={spacer} style:height="{first * height}px"></li>
{/if}
{#each rows.slice(first, last) as row (row.key)}
  {@render children(row)}
{/each}
{#if large}
  <li aria-hidden="true" style:height="{(rows.length - last) * height}px"></li>
{/if}

<style>
  :global(.tracklist ul:has(> .window-start)) { overflow-anchor: none; padding: 0; gap: 0; }
  :global(.tracklist .window-start ~ .trow *) { animation: none; }
  :global(.tracklist .window-start ~ .trow) { height: 60px; margin: 0; animation: none; }
</style>
