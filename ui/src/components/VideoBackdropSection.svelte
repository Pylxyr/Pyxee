<script lang="ts">
  import { backdropVideo, type VideoBackdropMode, type VideoHeight } from '$lib/backdropvideo.svelte';
  import { VIDEO_HEIGHTS } from '$lib/prefs.svelte';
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
    { id: 'youtube', label: 'Music video from YouTube' },
  ]);
  const heights = VIDEO_HEIGHTS.map((h) => ({ id: String(h), label: h === 2160 ? '4K' : `${h}p` }));
</script>

<section class="settings-section" aria-label="Video behind Now Playing">
  <h3 class="group-title">Video behind Now Playing</h3>
  <p class="muted">
    A video plays behind Now Playing, muted, only while Now Playing is open, the window is visible and a song plays: a video
    file of yours (MP4 or WebM, looping), or the playing song's music video from YouTube, in step with the song.
  </p>
  <div class="mt-3 flex flex-wrap items-center gap-2">
    <Segmented mode="toggle" items={items} value={backdropVideo.mode} onselect={(m) => backdropVideo.setMode(m)} label="Video behind Now Playing" />
  </div>
  {#if backdropVideo.mode === 'youtube'}
    <p class="muted mt-3" data-testid="video-youtube-note">
      Pyxee asks YouTube for the video of each YouTube song you play while Now Playing is open, and downloads its picture
      at the size you choose below (more data for a larger size). Songs from your own folders show none.
    </p>
    <div class="mt-2 flex flex-wrap items-center gap-2">
      <Segmented
        mode="toggle"
        items={heights}
        value={String(backdropVideo.maxHeight)}
        onselect={(h) => backdropVideo.setMaxHeight(Number(h) as VideoHeight)}
        label="Largest music video"
      />
    </div>
  {/if}
  <div class="mt-3 flex flex-wrap items-center gap-2">
    {#if backdropVideo.file}<span class="truncate" data-testid="backdrop-video-name">{backdropVideo.file.name}</span>{/if}
    <Button size="sm" disabled={!backend} onclick={() => backend && backdropVideo.pick(backend)}>{backdropVideo.file ? 'Choose another video' : 'Choose a video'}</Button>
    {#if backdropVideo.file}<Button size="sm" variant="quiet" onclick={() => backend && backdropVideo.clear(backend)}>Forget it</Button>{/if}
  </div>
</section>
