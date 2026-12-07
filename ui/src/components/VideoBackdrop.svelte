<script lang="ts">
  import { backdropVideo } from '$lib/backdropvideo.svelte';
  import { library } from '$lib/library.svelte';
  import { player } from '$lib/player.svelte';

  /**
   * The video behind Now Playing: muted, looping, under a veil of the page colour so the text on it keeps its contrast.
   * It plays only while a song plays and the window is visible; otherwise it holds still on its frame (a paused video
   * decodes nothing). This component only exists while Now Playing is open. A video that cannot be played is left out.
   */
  let el = $state<HTMLVideoElement>();
  let visible = $state(typeof document === 'undefined' || document.visibilityState !== 'hidden');
  let failed = $state<string | null>(null);

  $effect(() => {
    const b = library.backend;
    if (b) void backdropVideo.load(b);
  });
  $effect(() => {
    const seen = () => (visible = document.visibilityState !== 'hidden');
    document.addEventListener('visibilitychange', seen);
    return () => document.removeEventListener('visibilitychange', seen);
  });

  const url = $derived(backdropVideo.mode === 'file' ? (backdropVideo.file?.url ?? null) : null);
  const shown = $derived(url !== null && failed !== url);
  const running = $derived(shown && visible && player.isPlaying);

  $effect(() => {
    const v = el;
    if (!v) return;
    if (running) void v.play?.()?.catch(() => {});
    else v.pause?.();
  });
</script>

{#if shown}
  <video
    bind:this={el}
    class="np-video"
    data-testid="np-video"
    data-running={running ? '' : undefined}
    src={url}
    muted
    loop
    playsinline
    preload="metadata"
    disablepictureinpicture
    aria-hidden="true"
    onerror={() => (failed = url)}
  ></video>
  <div class="np-video-veil" aria-hidden="true"></div>
{/if}

<style>
  .np-video,
  .np-video-veil {
    position: absolute;
    inset: 0;
    z-index: -1;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }
  .np-video {
    object-fit: cover;
  }
  /* The page colour over the picture, so titles and controls keep their contrast on any video. */
  .np-video-veil {
    background: linear-gradient(180deg, color-mix(in srgb, var(--solid) 58%, transparent), color-mix(in srgb, var(--solid) 74%, transparent));
  }
</style>
