<script lang="ts">
  import { backdropVideo, type VideoBackdropMode } from '$lib/backdropvideo.svelte';
  import type { Backend } from '$lib/backend';
  import Button from './Button.svelte';
  import Segmented from './Segmented.svelte';

  /** Settings > Layout: the video behind Now Playing. */
  let { backend }: { backend: Backend | null } = $props();

  $effect(() => {
    if (backend) void backdropVideo.load(backend);
  });
  const items: { id: VideoBackdropMode; label: string; disabled?: boolean; title?: string }[] = $derived([
    { id: 'off', label: 'Off' },
    { id: 'file', label: 'My video file', disabled: !backdropVideo.file, title: backdropVideo.file ? undefined : 'Choose a video first' },
  ]);
</script>

<section class="settings-section" aria-label="Video behind Now Playing">
  <h3 class="group-title">Video behind Now Playing</h3>
  <p class="muted">
    A video of yours plays behind Now Playing, muted and looping, only while Now Playing is open, the window is visible and
    a song plays. MP4 or WebM.
  </p>
  <div class="mt-3 flex flex-wrap items-center gap-2">
    <Segmented mode="toggle" items={items} value={backdropVideo.mode} onselect={(m) => backdropVideo.setMode(m)} label="Video behind Now Playing" />
  </div>
  <div class="mt-3 flex flex-wrap items-center gap-2">
    {#if backdropVideo.file}<span class="truncate" data-testid="backdrop-video-name">{backdropVideo.file.name}</span>{/if}
    <Button size="sm" disabled={!backend} onclick={() => backend && backdropVideo.pick(backend)}>{backdropVideo.file ? 'Choose another video' : 'Choose a video'}</Button>
    {#if backdropVideo.file}<Button size="sm" variant="quiet" onclick={() => backend && backdropVideo.clear(backend)}>Forget it</Button>{/if}
  </div>
</section>
