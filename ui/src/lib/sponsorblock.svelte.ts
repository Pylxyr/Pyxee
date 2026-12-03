import type { Backend } from './backend';
import { messageOf } from './backend';
import type { SponsorBlockDto } from './bindings/SponsorBlockDto';

/** SponsorBlock: stepping over the parts of a song that are not the song. The engine does the stepping; this is its switchboard. */
class SponsorBlockStore {
  settings = $state<SponsorBlockDto>({ enabled: false, categories: ['music_offtopic', 'sponsor', 'selfpromo', 'interaction'], apiUrl: '' });
  /** Set when the last change was refused (for example a server address that is not https). */
  error = $state<string | null>(null);
  #backend: Backend | null = null;

  async init(backend: Backend) {
    this.#backend = backend;
    const saved = await backend.sponsorBlockGet().catch(() => null);
    if (saved) this.settings = saved;
  }

  async update(patch: Partial<SponsorBlockDto>) {
    const before = this.settings;
    const next = { ...before, ...patch };
    this.settings = next;
    if (!this.#backend) return;
    try {
      this.settings = await this.#backend.sponsorBlockSet(next);
      this.error = null;
    } catch (e) {
      this.settings = before;
      this.error = messageOf(e);
    }
  }

  toggleCategory(id: string, on: boolean) {
    const has = this.settings.categories.includes(id);
    if (on === has) return Promise.resolve();
    return this.update({ categories: on ? [...this.settings.categories, id] : this.settings.categories.filter((c) => c !== id) });
  }
}

export const sponsorBlock = new SponsorBlockStore();
