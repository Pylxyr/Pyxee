import type { Backend } from './backend';
import { messageOf } from './backend';
import type { BackdropVideoDto } from './bindings/BackdropVideoDto';
import { snackbar } from './snackbar.svelte';
import { prefs, type VideoBackdropMode } from './prefs.svelte';

export type { VideoBackdropMode };

/**
 * The video behind Now Playing (Settings > Layout): off, or a video file of yours. It plays muted and looping, and only
 * while Now Playing is open, the window is visible and a song plays (`VideoBackdrop.svelte` holds it to that).
 */
class BackdropVideo {
  get mode(): VideoBackdropMode {
    return prefs.videoBackdrop;
  }
  file = $state<BackdropVideoDto | null>(null);
  #asked = false;

  setMode(mode: VideoBackdropMode) {
    prefs.setVideoBackdrop(mode);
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
