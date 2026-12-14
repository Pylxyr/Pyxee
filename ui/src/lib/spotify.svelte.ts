import type { Backend } from './backend';
import { messageOf } from './backend';
import type { SpotifyPlaylistDto } from './bindings/SpotifyPlaylistDto';
import type { SpotifyStatusDto } from './bindings/SpotifyStatusDto';

/** The redirect address to register in the listener's Spotify app (any port is allowed for it). */
export const SPOTIFY_REDIRECT = 'http://127.0.0.1';
/** Where the listener makes their own Spotify app and finds its client id. */
export const SPOTIFY_DASHBOARD = 'https://developer.spotify.com/dashboard';

/** Is `raw` shaped like a Spotify client id (32 hexadecimal characters)? */
export function isClientId(raw: string): boolean {
  return /^[0-9a-f]{32}$/i.test(raw.trim());
}

/**
 * Importing the listener's own Spotify playlists (Settings > Connections, then Library): their own Spotify app (client
 * id), the sign-in, and their playlists. Nothing here plays Spotify audio: each song is looked up on YouTube Music.
 */
export class SpotifyStore {
  status = $state<SpotifyStatusDto>({ clientId: null, connected: false, signingIn: false, kept: false });
  /** A sign-in or sign-out is under way. */
  busy = $state(false);
  error = $state<string | null>(null);
  playlists = $state.raw<SpotifyPlaylistDto[]>([]);
  playlistsStatus = $state<'idle' | 'loading' | 'ready' | 'error'>('idle');
  playlistsError = $state<string | null>(null);
  #generation = 0;
  #backend: Backend | null = null;

  async init(backend: Backend) {
    const generation = ++this.#generation;
    this.#backend = backend;
    try {
      const status = await backend.spotifyStatus();
      if (generation === this.#generation) this.status = status;
    } catch {
      /* stays "not connected" */
    }
  }

  /** Saves the client id and signs in in the browser. Resolves to true when signed in. */
  async connect(clientId: string): Promise<boolean> {
    const backend = this.#backend;
    if (!backend || this.busy) return false;
    const generation = ++this.#generation;
    this.busy = true;
    this.error = null;
    this.status = { ...this.status, signingIn: true };
    try {
      const status = await backend.spotifyConnect(clientId.trim());
      if (generation !== this.#generation) return false;
      this.status = status;
      this.playlists = [];
      this.playlistsStatus = 'idle';
      return this.status.connected;
    } catch (e) {
      if (generation !== this.#generation) return false;
      this.error = messageOf(e);
      const status = await backend.spotifyStatus().catch(() => ({ ...this.status, signingIn: false }));
      if (generation === this.#generation) this.status = status;
      return false;
    } finally {
      if (generation === this.#generation) this.busy = false;
    }
  }

  async disconnect() {
    const backend = this.#backend;
    if (!backend) return;
    const generation = ++this.#generation;
    this.error = null;
    this.busy = true;
    this.playlists = [];
    this.playlistsStatus = 'idle';
    this.playlistsError = null;
    try {
      const status = await backend.spotifyDisconnect();
      if (generation === this.#generation) this.status = status;
    } catch (e) {
      if (generation !== this.#generation) return;
      this.error = messageOf(e);
      const status = await backend.spotifyStatus().catch(() => ({ ...this.status, signingIn: false }));
      if (generation === this.#generation) this.status = status;
    } finally {
      if (generation === this.#generation) this.busy = false;
    }
  }

  /** The listener's Liked Songs and playlists (asked again each time the import sheet opens). */
  async loadPlaylists() {
    const backend = this.#backend;
    if (!backend) return;
    const generation = this.#generation;
    this.playlistsStatus = 'loading';
    this.playlistsError = null;
    try {
      const playlists = await backend.spotifyPlaylists();
      if (generation !== this.#generation) return;
      this.playlists = playlists;
      this.playlistsStatus = 'ready';
    } catch (e) {
      if (generation !== this.#generation) return;
      this.playlistsError = messageOf(e);
      this.playlistsStatus = 'error';
      // A sign-in Spotify no longer takes was forgotten by the backend: show that.
      const status = await backend.spotifyStatus().catch(() => this.status);
      if (generation === this.#generation) this.status = status;
    }
  }
}

export const spotify = new SpotifyStore();
