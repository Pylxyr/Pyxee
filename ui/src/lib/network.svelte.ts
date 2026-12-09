import type { Backend } from './backend';

/**
 * Whether the device says it is online, and a counter that goes up every time it comes back online. Covers that could
 * not be fetched wait for that signal instead of polling while there is no connection (see Thumb.svelte). On a phone
 * also whether the connection is metered (mobile data, a hotspot), as Android reports it.
 */
class Network {
  online = $state(typeof navigator === 'undefined' ? true : navigator.onLine !== false);
  /** The connection is metered: what is fetched ahead waits unless allowed (Settings > Phone). Never on the desktop. */
  metered = $state(false);
  #phone: (() => void) | null = null;
  /** Bumped on every offline -> online change. */
  epoch = $state(0);
  #watching = false;

  /** Starts listening (once). */
  watch() {
    if (this.#watching || typeof window === 'undefined') return;
    this.#watching = true;
    window.addEventListener('online', () => {
      this.online = true;
      this.epoch++;
    });
    window.addEventListener('offline', () => {
      this.online = false;
    });
  }

  /** Follows the phone's own reports (Android's network callback is more exact than the web view's events). */
  async watchBackend(backend: Backend) {
    this.#phone?.();
    this.#phone = await backend.onNetwork((n) => {
      if (n.online && !this.online) this.epoch++;
      this.online = n.online;
      this.metered = n.metered;
    });
  }
}

export const network = new Network();
