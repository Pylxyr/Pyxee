import type { Backend } from './backend';
import { crossfadeCover } from './motion';
import { perfCounters } from './perf';
import type { CommandDto } from './bindings/CommandDto';
import type { EntryDto } from './bindings/EntryDto';
import type { FailureDto } from './bindings/FailureDto';
import type { PlayerStateDto } from './bindings/PlayerStateDto';
import type { RepeatDto } from './bindings/RepeatDto';
import type { RevivalDto } from './bindings/RevivalDto';
import type { TrackDto } from './bindings/TrackDto';

/** A position report older than this is not extended by the clock: reports have stopped (the window was asleep). */
export const STALE_AFTER_MS = 1500;

export const EMPTY_STATE: PlayerStateDto = {
  seq: 0, transport: { state: 'idle' }, audible: null, loading: null, positionMs: 0, repeat: 'off',
  shuffle: false, autoplay: true, canUndo: false, queue: [], current: null, upcoming: [],
  revival: null,
};

export function describeFailure(f: FailureDto, revival: RevivalDto | null = null): string {
  // The backend tries a song that failed for a reason that passes again by itself (after 2, 4, 8, 16, then every
  // 30 s); the message says so instead of asking for a press. No countdown: it would tick while nothing happens.
  if (revival) {
    switch (f.kind) {
      case 'offline': return 'The connection dropped. It will carry on by itself once it is back.';
      case 'rateLimited': return 'Too many requests. It will carry on by itself in a moment.';
      default: return 'It will be tried again by itself.';
    }
  }
  switch (f.kind) {
    case 'offline': return "You're offline. Check your connection and try again.";
    case 'rateLimited': return 'Too many requests. Wait a moment and try again.';
    case 'unavailable': return "This track isn't available.";
    case 'decode': return "This track couldn't be played.";
    case 'expired': return f.status ? `YouTube refused to send it (HTTP ${f.status}).` : 'YouTube refused to send it.';
    case 'fileMissing': return `${f.message.charAt(0).toUpperCase()}${f.message.slice(1)}.`;
    case 'other': return f.message;
  }
}

const NEXT_REPEAT: Record<RepeatDto, RepeatDto> = { off: 'all', all: 'one', one: 'off' };

/** UI-side view of the Rust player. State is only ever replaced by what the backend pushes. */
export class PlayerStore {
  /**
   * What the backend last pushed as a whole (queue, transport, ...). Replaced only by a full state, never by a
   * position-only push: a value that is replaced four times a second would make everything that reads anything from
   * it (the queue, the up-next list, the shown song) run again four times a second. `positionMs` and `seq` inside
   * it are those of the last full state: read the position from `positionMs` below.
   */
  #state = $state.raw<PlayerStateDto>(EMPTY_STATE);
  /** Where the song is, apart from the rest so that only what shows the position follows the 4 Hz pushes. */
  positionMs = $state(0);
  /** The newest `seq` seen, from a full state or a position-only push. */
  #seq = 0;
  /** The `seq` of the newest full state taken (shown, or waiting for its cover dissolve): older ones are dropped. */
  #stateSeq = 0;
  /** When `positionMs` was last set: what lets a lyric line change at its own time between the (1 Hz) reports. */
  #positionAt = Date.now();
  ready = $state(false);
  catalog = $state<TrackDto[] | null>(null);
  #backend: Backend | null = null;
  #unlisten: (() => void) | null = null;
  /** The window may have been asleep (hidden in the tray) while pushes went by: ask again when it wakes. */
  get state(): PlayerStateDto {
    return this.#state;
  }
  /** A whole state: it also sets the position and the ordering counter. (Only the backend's pushes, and tests.) */
  set state(s: PlayerStateDto) {
    this.#state = s;
    this.positionMs = s.positionMs;
    this.#positionAt = Date.now();
    this.#seq = s.seq;
    this.#stateSeq = s.seq;
  }
  /** How long ago the position was last reported. */
  positionAgeMs(): number {
    return Math.max(0, Date.now() - this.#positionAt);
  }
  /** Where the song is now: the last report plus the time since it while playing (never more than a report's gap). */
  estimatedPositionMs(): number {
    return this.positionMs + (this.isPlaying ? Math.min(this.positionAgeMs(), STALE_AFTER_MS) : 0);
  }
  #wake = () => {
    if (!document.hidden) void this.resync();
  };

  /** What the user sees as the current track: audible, else loading, else the restored selection. */
  shown = $derived(this.entry(this.state.audible) ?? this.entry(this.state.loading) ?? this.entry(this.state.current));
  isPlaying = $derived(this.state.transport.state === 'playing');
  isBusy = $derived(this.state.transport.state === 'loading' || this.state.transport.state === 'stalled');
  failure = $derived(this.state.transport.state === 'failed' ? this.state.transport.failure : null);
  /** The backend's next attempt at the failed song by itself, or null when it waits for Retry. */
  revival = $derived(this.failure ? this.state.revival : null);
  durationMs = $derived(this.shown?.track.durationMs ?? null);
  /** What audio each queue entry's stream carries ("Opus · 139 kbps"), by entry id, as the backend reported it once the stream opened. */
  qualities = $state<Record<number, string>>({});
  #qualityOrder: number[] = [];
  /** How loud each queue entry's song is from start to end (0-255 per stretch), by entry id, once its source has been measured. */
  shapes = $state<Record<number, number[]>>({});
  #shapeOrder: number[] = [];
  /** The shown song's loudness shape, or null until it is measured (and for a stream that could not be). */
  shape = $derived(this.shown ? (this.shapes[this.shown.id] ?? null) : null);
  /** The quality of the shown song's stream, once known. */
  quality = $derived(this.shown ? (this.qualities[this.shown.id] ?? null) : null);
  upNext = $derived(this.state.upcoming.map((id) => this.entry(id)).filter((e): e is EntryDto => e != null));

  entry(id: number | null, from: PlayerStateDto = this.state): EntryDto | null {
    return id == null ? null : (from.queue.find((e) => e.id === id) ?? null);
  }

  /** The song `shown` would be for a state that has not been applied yet. */
  #shownIn(s: PlayerStateDto): EntryDto | null {
    return this.entry(s.audible, s) ?? this.entry(s.loading, s) ?? this.entry(s.current, s);
  }

  async init(backend: Backend) {
    this.#unlisten?.();
    this.#backend = backend;
    this.state = EMPTY_STATE; // a new backend counts its states from the start
    this.qualities = {};
    this.#qualityOrder = [];
    this.shapes = {};
    this.#shapeOrder = [];
    const stopState = await backend.onState((s) => {
      perfCounters.state++;
      this.#apply(s);
    });
    const stopPosition = await backend.onPosition((p) => {
      perfCounters.position++;
      if (p.seq >= this.#seq) {
        this.#seq = p.seq;
        this.positionMs = p.positionMs;
        this.#positionAt = Date.now();
      }
    });
    const stopQuality = await backend.onQuality((q) => {
      if (!(q.id in this.qualities)) {
        this.#qualityOrder.push(q.id);
        // Only the songs near the playing one are ever shown: a long session does not keep every label.
        while (this.#qualityOrder.length > 64) delete this.qualities[this.#qualityOrder.shift()!];
      }
      this.qualities[q.id] = q.label;
    });
    const stopShape = await backend.onShape((s) => {
      if (!(s.id in this.shapes)) {
        this.#shapeOrder.push(s.id);
        while (this.#shapeOrder.length > 16) delete this.shapes[this.#shapeOrder.shift()!];
      }
      this.shapes[s.id] = s.bins;
    });
    this.#unlisten = () => {
      stopState();
      stopPosition();
      stopQuality();
      stopShape();
    };
    if (typeof document !== 'undefined') {
      document.removeEventListener('visibilitychange', this.#wake);
      document.addEventListener('visibilitychange', this.#wake);
    }
    // Not a plain assignment: a state pushed while this answer was on its way is newer than the answer.
    this.#apply(await backend.getState());
    this.ready = true;
    this.catalog = await backend.devCatalog().catch(() => []);
  }

  /**
   * Keeps the newest state. Two threads publish, and a slow answer to `getState` can land after a push, so an arrival
   * is not necessarily the latest: of two full states the higher `seq` wins and the older one is dropped. A position
   * push is not a state: it is only sent when nothing but the position moved since the last full state, so a full state
   * that arrives after a newer position push is still the newest *state* (it may be the pause that push builds on).
   * It is applied, and the position stays where the newer push put it.
   *
   * A state that changes the cover is committed inside a view transition, which runs a frame later. A newer state may
   * arrive (and be committed at once) in between; the older one then gives way instead of overwriting it.
   */
  #apply(s: PlayerStateDto) {
    if (s.seq < this.#stateSeq) return;
    this.#stateSeq = s.seq;
    const commit = () => {
      if (s.seq < this.#stateSeq) return;
      // Read when the state goes in: a position push may have landed while it waited.
      const newer = s.seq < this.#seq ? { ms: this.positionMs, at: this.#positionAt, seq: this.#seq } : null;
      this.state = s;
      if (newer) {
        this.positionMs = newer.ms;
        this.#positionAt = newer.at;
        this.#seq = newer.seq;
      }
    };
    // Another song's cover is coming up: the browser carries it in (from the list it was started from, or past the old one).
    const was = this.shown?.track.key ?? null;
    const next = this.#shownIn(s)?.track.key ?? null;
    if (was !== null && next !== null && was !== next) {
      // Which way the queue moved: a song further down is forward, one further up is back.
      const from = this.state.queue.findIndex((e) => e.track.key === was);
      const to = s.queue.findIndex((e) => e.track.key === next);
      crossfadeCover(commit, from >= 0 && to >= 0 && to < from ? -1 : 1);
    } else commit();
  }

  /** Takes the backend's state again (what is shown stays if it cannot be read). */
  async resync() {
    try {
      const s = await this.#backend?.getState();
      if (s) this.#apply(s);
    } catch {
      /* keep what is shown; the next push replaces it */
    }
  }

  dispatch(command: CommandDto): Promise<void> {
    return this.#backend?.dispatch(command) ?? Promise.resolve();
  }

  setVolume = (percent: number): Promise<void> => this.#backend?.setVolume(percent) ?? Promise.resolve();
  setCrossfade = (seconds: number): Promise<void> => this.#backend?.setCrossfade(seconds) ?? Promise.resolve();
  setAutomix = (on: boolean): Promise<void> => this.#backend?.setAutomix(on) ?? Promise.resolve();
  setLeveling = (on: boolean): Promise<void> => this.#backend?.setLeveling(on) ?? Promise.resolve();
  setLevelTarget = (lufs: number): Promise<void> => this.#backend?.setLevelTarget(lufs) ?? Promise.resolve();
  setYtdlp = (on: boolean): Promise<void> => this.#backend?.setYtdlp(on) ?? Promise.resolve();
  toggle = () => this.dispatch({ type: 'toggle' });
  next = () => this.dispatch({ type: 'next' });
  previous = () => this.dispatch({ type: 'previous' });
  seek = (ms: number) => this.dispatch({ type: 'seek', ms: Math.max(0, Math.round(ms)) });
  retry = () => this.dispatch({ type: 'retry' });
  toggleShuffle = () => this.dispatch({ type: 'setShuffle', on: !this.state.shuffle });
  cycleRepeat = () => this.dispatch({ type: 'setRepeat', repeat: NEXT_REPEAT[this.state.repeat] });
  playTracks = (tracks: TrackDto[], start = 0) => this.dispatch({ type: 'playTracks', tracks, start });
  playEntry = (id: number) => this.dispatch({ type: 'playEntry', id });
  playNext = (track: TrackDto) => this.dispatch({ type: 'playNext', track });
  addToQueue = (track: TrackDto) => this.dispatch({ type: 'addToQueue', track });
  /** Several songs right after the current one, playing in this order (a selection). */
  playAllNext = (tracks: TrackDto[]) => this.dispatch({ type: 'playAllNext', tracks });
  /** Several songs at the end of the queue, in this order. */
  addAllToQueue = (tracks: TrackDto[]) => this.dispatch({ type: 'addAllToQueue', tracks });
  remove = (id: number) => this.dispatch({ type: 'remove', id });
  /** Reorders Up next; `to` counts among the upcoming songs (0 = plays next). */
  moveUpcoming = (id: number, to: number) => this.dispatch({ type: 'moveUpcoming', id, to });
  undo = () => this.dispatch({ type: 'undo' });
}

export const player = new PlayerStore();
