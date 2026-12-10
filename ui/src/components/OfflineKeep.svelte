<script lang="ts">
  /** Keep offline: a list's songs are downloaded to this device in the background, and stay. Pressed while kept. */
  import Button from './Button.svelte';
  import Icon from './Icon.svelte';
  import { offlineLists } from '$lib/offline.svelte';
  import { library } from '$lib/library.svelte';

  let { list, name, disabled = false }: {
    /** `liked` or `playlist:<id>`. */
    list: string;
    /** What the list is called in the messages. */
    name: string;
    disabled?: boolean;
  } = $props();

  $effect(() => {
    void library.backend;
    void offlineLists.follow();
  });

  const kept = $derived(offlineLists.kept(list));
</script>

<Button
  {disabled}
  aria-pressed={kept}
  onclick={() => void offlineLists.toggle(list, name)}
  title={kept ? 'Stop keeping these songs on this device' : 'Download these songs, so they play without the network'}
  data-testid="offline-keep"
><Icon name={kept ? 'check' : 'download'} size={16} />{kept ? 'Kept offline' : 'Keep offline'}</Button>
