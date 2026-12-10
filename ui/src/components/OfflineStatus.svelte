<script lang="ts">
  /** How much of a list kept offline is on this device, with a bar while its songs download. Nothing for other lists. */
  import TaskProgress from './TaskProgress.svelte';
  import { offlineDownloading, offlineLine, offlineLists } from '$lib/offline.svelte';
  import { library } from '$lib/library.svelte';

  let { list, class: cls = '' }: { list: string; class?: string } = $props();

  $effect(() => {
    void library.backend;
    void offlineLists.follow();
  });

  const line = $derived(offlineLine(offlineLists.status, list));
  const entry = $derived(offlineLists.list(list));
  const downloading = $derived(offlineDownloading(offlineLists.status, list));
</script>

{#if entry && downloading}
  <TaskProgress
    class={cls}
    label="Downloading for offline"
    done={entry.kept}
    total={entry.songs}
    testid="offline-progress"
  />
{:else if line}
  <p class="muted t-caption {cls}" role="status" data-testid="offline-status">{line}</p>
{/if}
