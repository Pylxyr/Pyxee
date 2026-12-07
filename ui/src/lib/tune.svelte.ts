import type { Backend } from './backend';
import { messageOf } from './backend';
import type { TuneDto } from './bindings/TuneDto';
import { NORMAL_TUNE, clampPitch, clampTempo } from './tune';

/**
 * Tempo and pitch. A change shows at once and goes to the audio engine at once; `save: false` is for the middle of a
 * drag (the engine hears every step, the settings file is written once, when the slider is let go).
 */
class TuneStore {
  settings = $state<TuneDto>({ ...NORMAL_TUNE });
  /** Set when the last change could not be applied. */
  error = $state<string | null>(null);
  #backend: Backend | null = null;

  async init(backend: Backend) {
    this.#backend = backend;
    const saved = await backend.tuneGet().catch(() => null);
    if (saved) this.settings = saved;
  }

  async update(patch: Partial<TuneDto>, save: boolean) {
    const next: TuneDto = { ...this.settings, ...patch };
    next.tempo = clampTempo(next.tempo);
    next.pitch = clampPitch(next.pitch);
    this.settings = next;
    if (!this.#backend) return;
    try {
      await this.#backend.tuneSet(next, save);
      this.error = null;
    } catch (e) {
      this.error = messageOf(e);
    }
  }
}

export const tune = new TuneStore();
