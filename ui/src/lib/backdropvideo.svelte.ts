import type { Backend } from './backend';
import { messageOf } from './backend';
import type { BackdropVideoDto } from './bindings/BackdropVideoDto';
import { snackbar } from './snackbar.svelte';
import type { VideoStreamDto } from './bindings/VideoStreamDto';
import { prefs, type VideoBackdropMode, type VideoHeight } from './prefs.svelte';

export type { VideoBackdropMode, VideoHeight };

/**
 * The stream to show of a music video's streams (tallest first, as the backend gives them): the first one this window
 * says it can play. `canPlay` is `HTMLMediaElement.canPlayType`, which answers "", "maybe" or "probably".
 */
export function pickStream(streams: VideoStreamDto[], canPlay: (mime: string) => string): VideoStreamDto | null {
  return streams.find((s) => canPlay(s.mime) !== '') ?? null;
}

/** How far (in seconds) the picture may drift from the sound before it is moved back to it. */
export const DRIFT_S = 1;

/** Where the video should be put back to, or null when it is close enough to `songS` (or that is past its end). */
export function resync(videoS: number, songS: number, durationS: number): number | null {
  if (!Number.isFinite(songS) || songS < 0) return null;
  if (Number.isFinite(durationS) && durationS > 0 && songS >= durationS) return null;
  return Math.abs(videoS - songS) > DRIFT_S ? songS : null;
}

/**
 * The video behind Now Playing (Settings > Layout): off, a video file of yours (muted, looping), or the playing song's
 * music video from YouTube (muted, kept in step with the song). Either plays only while Now Playing is open, the window
 * is visible and a song plays (`VideoBackdrop.svelte` holds it to that); a music video is not even asked for otherwise.
 */
class BackdropVideo {
  get mode(): VideoBackdropMode {
    return prefs.videoBackdrop;
  }
  file = $state<BackdropVideoDto | null>(null);
  #asked = false;

  get maxHeight(): VideoHeight {
    return prefs.videoMaxHeight;
  }

  setMode(mode: VideoBackdropMode) {
    prefs.setVideoBackdrop(mode);
  }
  setMaxHeight(h: VideoHeight) {
    prefs.setVideoMaxHeight(h);
  }

  /** Asks the backend once which file was chosen (it keeps the choice in the data folder). */
  async load(backend: Backend) {
    if (this.#asked) return;
    this.#asked = true;
    this.file = await backend.backdropVideoGet().catch(() => null);
  }

  async pick(backend: Backend) {
    try {
      const picked = await backend.backdropVideoPick();
      if (!picked) return;
      this.file = picked;
      this.setMode('file');
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  async clear(backend: Backend) {
    try {
      await backend.backdropVideoClear();
      this.file = null;
      this.setMode('off');
    } catch (e) {
      snackbar.push(messageOf(e));
    }
  }

  /** Test seam: forget what was asked. */
  reset() {
    this.#asked = false;
    this.file = null;
  }
}

export const backdropVideo = new BackdropVideo();
