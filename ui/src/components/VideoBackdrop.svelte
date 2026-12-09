<script lang="ts">
  import { backdropVideo, pickStream, resync } from '$lib/backdropvideo.svelte';
  import { isLocalKey } from '$lib/keys';
  import { library } from '$lib/library.svelte';
  import { player } from '$lib/player.svelte';
  import { network } from '$lib/network.svelte';
  import { prefs } from '$lib/prefs.svelte';

  /**
   * The video behind Now Playing, muted, under a veil of the page colour so the text on it keeps its contrast: a video
   * file of yours (looping), or the playing song's music video from YouTube (kept in step with the song). It plays only
   * while a song plays and the window is visible; otherwise it holds still on its frame (a paused video decodes nothing),
   * and a music video is not asked for. This component only exists while Now Playing is open. A video that cannot be
   * played is left out.
   */
  let el = $state<HTMLVideoElement>();
  let visible = $state(typeof document === 'undefined' || document.visibilityState !== 'hidden');
  let failed = $state<string | null>(null);
  /** The music video found for a song, at a height: what `url` shows while that song is the one shown. */
  let found = $state<{ key: string; height: number; url: string | null } | null>(null);
  /** The last song and height asked for, so that a song without a video is asked about once. */
  let asked = '';

  $effect(() => {
    const b = library.backend;
    if (b) void backdropVideo.load(b);
  });
  $effect(() => {
    const seen = () => (visible = document.visibilityState !== 'hidden');
    document.addEventListener('visibilitychange', seen);
    return () => document.removeEventListener('visibilitychange', seen);
  });

  const songKey = $derived(player.shown?.track.key ?? null);
  const youtube = $derived(backdropVideo.mode === 'youtube');
  // On mobile data the music video is not fetched unless the listener allowed it (Settings > Phone).
  const ahead = $derived(!network.metered || prefs.fetchAheadOnMetered);
  const videoKey = $derived(youtube && ahead && songKey && !isLocalKey(songKey) ? songKey : null);
  const live = $derived(visible && player.isPlaying);

  // The music video is asked for only while it would be seen: Now Playing open (this component), window visible, a song playing.
  $effect(() => {
    const key = videoKey;
    const height = backdropVideo.maxHeight;
    const b = library.backend;
    if (!key || !b || !live) return;
    const tag = `${key}@${height}`;
    if (asked === tag) return;
    asked = tag;
    b.videoStreamsGet(key, height).then(
      (streams) => {
        const probe = document.createElement('video');
        const best = pickStream(streams, (mime) => probe.canPlayType(mime));
        if (asked === tag) found = { key, height, url: best?.url ?? null };
      },
      () => {
        if (asked === tag) found = { key, height, url: null };
      },
    );
  });

  const url = $derived.by(() => {
    if (backdropVideo.mode === 'file') return backdropVideo.file?.url ?? null;
    if (videoKey && found && found.key === videoKey && found.height === backdropVideo.maxHeight) return found.url;
    return null;
  });
  const shown = $derived(url !== null && failed !== url);
  const running = $derived(shown && live);

  /** Puts the music video back where the song is, when it has drifted by more than a second. */
  function follow() {
    const v = el;
    if (!v || !youtube || v.readyState < 1) return;
    const to = resync(v.currentTime, player.estimatedPositionMs() / 1000, v.duration);
    if (to !== null) v.currentTime = to;
  }

  $effect(() => {
    const v = el;
    if (!v) return;
    if (running) void v.play?.()?.catch(() => {});
    else v.pause?.();
  });
  // Each position report (and a seek) brings the picture back to the sound if it has wandered.
  $effect(() => {
    void player.positionMs;
    if (running) follow();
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
    loop={!youtube}
    playsinline
    preload="metadata"
    disablepictureinpicture
    aria-hidden="true"
    onloadedmetadata={follow}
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
