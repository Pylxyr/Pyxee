import { describe, expect, it, vi } from 'vitest';
import type { Backend } from './backend';
import type { CommandDto } from './bindings/CommandDto';
import type { PlayerStateDto } from './bindings/PlayerStateDto';
import type { PositionDto } from './bindings/PositionDto';
import { DEMO_TRACKS, MockBackend } from './mock';
import { EMPTY_STATE, PlayerStore, describeFailure } from './player.svelte';
import { noDiagnostics, noLibrary, noShell } from './test-utils';

/** A backend that records commands and lets the test push state, like Rust does. */
function stub(initial: PlayerStateDto = EMPTY_STATE) {
  const sent: CommandDto[] = [];
  let push: (s: PlayerStateDto) => void = () => {};
  const backend: Backend = {
    ...noLibrary,
    ...noDiagnostics,
    ...noShell,
    getState: async () => initial,
    dispatch: async (c) => void sent.push(c),
    onState: async (cb) => ((push = cb), () => {}),
    onPosition: async () => () => {},
    onQuality: async () => () => {},
    onShape: async () => () => {},
    windowInfo: async () => ({ backdrop: 'none' }),
    setVolume: async () => {},
    setCrossfade: async () => {},
    setAutomix: async () => {},
    setLeveling: async () => {},
    setLevelTarget: async () => {},
    setYtdlp: async () => {},
    devCatalog: async () => DEMO_TRACKS,
    search: async () => ({ items: [] }),
    suggest: async () => [],
    searchFilters: async () => [],
  };
  return { backend, sent, push: (s: PlayerStateDto) => push(s) };
}

const entry = (id: number, key = `k${id}`) => ({
  id, origin: 'user' as const,
  track: { key, title: `Title ${id}`, artist: 'Artist', durationMs: 30_000, thumbnail: null },
});

/** Pretends the window is hidden (tray) or shown, and tells the page, like the browser does. */
function setHidden(hidden: boolean) {
  Object.defineProperty(document, 'hidden', { configurable: true, get: () => hidden });
  document.dispatchEvent(new Event('visibilitychange'));
}

describe('PlayerStore', () => {
  it('takes the backend state again when the page wakes up, and not while it is hidden', async () => {
    let current: PlayerStateDto = EMPTY_STATE;
    let reads = 0;
    const backend: Backend = {
      ...stub().backend,
      getState: async () => (reads++, current),
    };
    const p = new PlayerStore();
    await p.init(backend);
    expect(reads).toBe(1);
    current = { ...EMPTY_STATE, shuffle: true };
    setHidden(true);
    await Promise.resolve();
    expect(reads, 'hiding asks nothing').toBe(1);
    expect(p.state.shuffle).toBe(false);
    setHidden(false);
    await vi.waitFor(() => expect(p.state.shuffle).toBe(true));
    expect(reads).toBe(2);
  });

  /** View transitions that run their update only when told, and a cover on screen for the dissolve to name. */
  function heldTransitions() {
    const held: (() => unknown)[] = [];
    const doc = document as unknown as { startViewTransition?: (cb: () => Promise<void>) => unknown };
    doc.startViewTransition = (cb) => {
      held.push(cb);
      return { ready: Promise.resolve(), updateCallbackDone: Promise.resolve(), finished: Promise.resolve() };
    };
    const cover = document.body.appendChild(document.createElement('div'));
    cover.setAttribute('data-np-source', '');
    cover.getClientRects = () => [{}] as unknown as DOMRectList;
    return {
      run: async () => {
        for (const cb of held.splice(0)) await cb();
      },
      count: () => held.length,
      restore: () => {
        delete doc.startViewTransition;
        cover.remove();
      },
    };
  }
  const playing = (seq: number, audible: number): PlayerStateDto => ({ ...EMPTY_STATE, seq, transport: { state: 'playing', id: audible }, audible, current: audible, queue: [entry(1), entry(2)] });

  it('a state waiting for its cover dissolve does not overwrite a newer one that went in first', async () => {
    const t = heldTransitions();
    try {
      const { backend, push } = stub(playing(1, 1));
      const p = new PlayerStore();
      await p.init(backend);
      push(playing(2, 2)); // another cover: held for the dissolve
      expect(t.count()).toBe(1);
      expect(p.state.seq).toBe(1);
      push(playing(3, 1)); // back to the first song before the held one went in: shown at once
      expect(p.state.seq).toBe(3);
      await t.run();
      expect(p.state.seq).toBe(3);
      expect(p.shown?.id).toBe(1);
    } finally {
      t.restore();
    }
  });

  it('keeps a position that arrived while a state waited for its cover dissolve', async () => {
    const t = heldTransitions();
    try {
      let position: (p: PositionDto) => void = () => {};
      const { backend, push } = stub(playing(1, 1));
      const p = new PlayerStore();
      await p.init({ ...backend, onPosition: async (cb) => ((position = cb), () => {}) });
      push(playing(2, 2));
      position({ seq: 3, positionMs: 700 });
      await t.run();
      expect(p.shown?.id).toBe(2);
      expect(p.positionMs).toBe(700);
    } finally {
      t.restore();
    }
  });

  it('keeps what it shows when the state cannot be read on waking', async () => {
    let fail = false;
    const backend: Backend = {
      ...stub().backend,
      getState: async () => {
        if (fail) throw new Error('not now');
        return { ...EMPTY_STATE, shuffle: true };
      },
    };
    const p = new PlayerStore();
    await p.init(backend);
    fail = true;
    await p.resync();
    expect(p.state.shuffle).toBe(true);
  });

  it('loads state and the demo catalog on init', async () => {
    const p = new PlayerStore();
    expect(p.ready).toBe(false);
    await p.init(new MockBackend());
    expect(p.ready).toBe(true);
    expect(p.catalog).toHaveLength(DEMO_TRACKS.length);
    expect(p.shown).toBeNull();
  });

  it('shows the loading track until the audible one takes over', async () => {
    const mock = new MockBackend();
    const p = new PlayerStore();
    await p.init(mock);
    await p.playTracks(DEMO_TRACKS.slice(0, 2));
    expect(p.shown?.track.key).toBe('demo:0');
    expect(p.state.audible).toBeNull();
    expect(p.isBusy).toBe(true);
    expect(p.isPlaying).toBe(false);
    mock.tick(600);
    expect(p.isPlaying).toBe(true);
    expect(p.state.audible).toBe(p.shown?.id);
  });

  it('knows the audio quality of the shown song once its stream has opened, and forgets old ones', async () => {
    const mock = new MockBackend();
    const p = new PlayerStore();
    await p.init(mock);
    await p.playTracks(DEMO_TRACKS.slice(0, 2));
    expect(p.quality).toBeNull(); // nothing has opened yet
    const [first, second] = p.state.queue.map((e) => e.id);
    mock.emitQuality(second!, 'AAC \u00b7 129 kbps'); // the next song's stream opened early (prefetch)
    expect(p.quality).toBeNull();
    mock.emitQuality(first!, 'Opus \u00b7 139 kbps');
    expect(p.quality).toBe('Opus \u00b7 139 kbps');
    for (let id = 1000; id < 1100; id++) mock.emitQuality(id, 'MP3');
    expect(Object.keys(p.qualities).length).toBeLessThanOrEqual(64);
    expect(p.qualities[first!]).toBeUndefined(); // the oldest were dropped
  });

  it('keeps the loudness shape of the shown song, and only the latest few', async () => {
    const mock = new MockBackend();
    const p = new PlayerStore();
    await p.init(mock);
    await p.playTracks(DEMO_TRACKS.slice(0, 2));
    const [first, second] = p.state.queue.map((e) => e.id);
    expect(p.shape).toBeNull(); // not measured yet
    mock.emitShape(second!, [1, 2, 3]); // the next song was measured early (prefetch)
    expect(p.shape).toBeNull();
    mock.emitShape(first!, [10, 20, 30]);
    expect(p.shape).toEqual([10, 20, 30]);
    for (let id = 1000; id < 1040; id++) mock.emitShape(id, [0]);
    expect(Object.keys(p.shapes).length).toBeLessThanOrEqual(16);
    expect(p.shapes[first!]).toBeUndefined(); // the oldest were dropped
  });

  it('never changes state locally: only backend pushes do', async () => {
    const s = stub();
    const p = new PlayerStore();
    await p.init(s.backend);
    await p.toggle();
    expect(s.sent).toEqual([{ type: 'toggle' }]);
    expect(p.state).toEqual(EMPTY_STATE);
  });

  it('keeps showing what is audible while the backend already knows about a later current track', async () => {
    const s = stub();
    const p = new PlayerStore();
    await p.init(s.backend);
    s.push({ ...EMPTY_STATE, queue: [entry(1), entry(2)], current: 2, audible: 1, upcoming: [2], transport: { state: 'playing', id: 1 } });
    expect(p.shown?.id).toBe(1);
    expect(p.upNext.map((e) => e.id)).toEqual([2]);
  });

  it('exposes failures with a human message', async () => {
    const s = stub();
    const p = new PlayerStore();
    await p.init(s.backend);
    s.push({ ...EMPTY_STATE, queue: [entry(1)], current: 1, transport: { state: 'failed', id: 1, failure: { kind: 'offline' } } });
    expect(p.failure).toEqual({ kind: 'offline' });
    expect(describeFailure(p.failure!)).toMatch(/offline/i);
    expect(p.revival).toBeNull();
    await p.retry();
    expect(s.sent.at(-1)).toEqual({ type: 'retry' });
  });

  it('says a song that failed while offline will carry on by itself', async () => {
    const s = stub();
    const p = new PlayerStore();
    await p.init(s.backend);
    const revival = { attempt: 2, afterMs: 4000 };
    s.push({ ...EMPTY_STATE, seq: 1, queue: [entry(1)], current: 1, transport: { state: 'failed', id: 1, failure: { kind: 'offline' } }, revival });
    expect(p.revival).toEqual(revival);
    expect(describeFailure(p.failure!, p.revival)).toMatch(/by itself/);
    expect(describeFailure(p.failure!, p.revival)).not.toMatch(/\d/);
    s.push({ ...EMPTY_STATE, seq: 2, queue: [entry(1)], current: 1, transport: { state: 'playing', id: 1 }, revival });
    expect(p.revival).toBeNull();
  });

  it('cycles repeat off -> all -> one -> off', async () => {
    const s = stub();
    const p = new PlayerStore();
    await p.init(s.backend);
    for (const repeat of ['off', 'all', 'one'] as const) {
      s.push({ ...EMPTY_STATE, repeat });
      await p.cycleRepeat();
    }
    expect(s.sent).toEqual([
      { type: 'setRepeat', repeat: 'all' },
      { type: 'setRepeat', repeat: 'one' },
      { type: 'setRepeat', repeat: 'off' },
    ]);
  });

  it('rounds and clamps seek positions', async () => {
    const s = stub();
    const p = new PlayerStore();
    await p.init(s.backend);
    await p.seek(1234.6);
    await p.seek(-50);
    expect(s.sent).toEqual([{ type: 'seek', ms: 1235 }, { type: 'seek', ms: 0 }]);
  });
});

describe('describeFailure', () => {
  it('has a message for every failure kind', () => {
    for (const f of [
      { kind: 'offline' }, { kind: 'rateLimited' }, { kind: 'unavailable' },
      { kind: 'decode' }, { kind: 'expired', status: 403 }, { kind: 'expired', status: null },
      { kind: 'other', message: 'boom' }, { kind: 'fileMissing', message: 'its file is gone' },
    ] as const) {
      expect(describeFailure(f).length).toBeGreaterThan(3);
    }
    expect(describeFailure({ kind: 'other', message: 'boom' })).toBe('boom');
    expect(describeFailure({ kind: 'fileMissing', message: 'its file is no longer in D:\\Music (moved, renamed or deleted)' })).toBe('Its file is no longer in D:\\Music (moved, renamed or deleted).');
    expect(describeFailure({ kind: 'expired', status: 403 })).toBe('YouTube refused to send it (HTTP 403).');
    expect(describeFailure({ kind: 'expired', status: null })).toBe('YouTube refused to send it.');
    expect(describeFailure({ kind: 'rateLimited' }, { attempt: 1, afterMs: 2000 })).toMatch(/by itself/);
  });
});

describe('stale player states', () => {
  it('a state that arrives after a newer one is dropped', async () => {
    let pushed: (s: PlayerStateDto) => void = () => {};
    const state = (seq: number, positionMs: number): PlayerStateDto => ({ ...EMPTY_STATE, seq, positionMs });
    const backend = {
      onState: async (cb: (s: PlayerStateDto) => void) => ((pushed = cb), () => {}),
      onPosition: async () => () => {},
      onQuality: async () => () => {},
      onShape: async () => () => {},
      getState: async () => state(3, 300),
      devCatalog: async () => [],
    } as unknown as Backend;
    const store = new PlayerStore();
    await store.init(backend);
    pushed(state(5, 500));
    pushed(state(4, 400)); // published earlier by another thread, delivered later
    expect(store.positionMs).toBe(500);
  });
});

describe('position-only pushes', () => {
  it('move the position, keep the rest, and obey the same ordering', async () => {
    let pushState: (s: PlayerStateDto) => void = () => {};
    let pushPos: (p: PositionDto) => void = () => {};
    const backend = {
      onState: async (cb: (s: PlayerStateDto) => void) => ((pushState = cb), () => {}),
      onPosition: async (cb: (p: PositionDto) => void) => ((pushPos = cb), () => {}),
      onQuality: async () => () => {},
      onShape: async () => () => {},
      getState: async () => ({ ...EMPTY_STATE, seq: 1 }),
      devCatalog: async () => [],
    } as unknown as Backend;
    const store = new PlayerStore();
    await store.init(backend);
    pushState({ ...EMPTY_STATE, seq: 5, shuffle: true, positionMs: 100 });
    pushPos({ seq: 6, positionMs: 350 });
    expect(store.positionMs).toBe(350);
    expect(store.state.shuffle).toBe(true);
    pushPos({ seq: 4, positionMs: 50 }); // older than what is shown
    expect(store.positionMs).toBe(350);
    pushState({ ...EMPTY_STATE, seq: 6, shuffle: false, positionMs: 360 }); // same seq as the push: not older
    expect(store.positionMs).toBe(360);
    pushState({ ...EMPTY_STATE, seq: 5, shuffle: true, positionMs: 100 }); // older than the push before it
    expect(store.state.shuffle).toBe(false);
  });
});

describe('a full state that arrives after a position-only push', () => {
  // Two threads publish (the media keys and the engine), and what one sends can arrive after what the other sent
  // next. A position-only push is only sent when nothing but the position moved since the last full state, so that
  // state is the one the push builds on: dropping it would drop what it announced, such as the pause.
  it('is still applied, and the position stays where the newer push put it', async () => {
    let pushState: (s: PlayerStateDto) => void = () => {};
    let pushPos: (p: PositionDto) => void = () => {};
    const backend = {
      onState: async (cb: (s: PlayerStateDto) => void) => ((pushState = cb), () => {}),
      onPosition: async (cb: (p: PositionDto) => void) => ((pushPos = cb), () => {}),
      onQuality: async () => () => {},
      onShape: async () => () => {},
      getState: async () => ({ ...EMPTY_STATE, seq: 1 }),
      devCatalog: async () => [],
    } as unknown as Backend;
    const store = new PlayerStore();
    await store.init(backend);
    pushState({ ...EMPTY_STATE, seq: 5, transport: { state: 'playing', id: 1 }, positionMs: 100 });
    expect(store.isPlaying).toBe(true);
    pushPos({ seq: 7, positionMs: 700 }); // sent after the pause, delivered first
    pushState({ ...EMPTY_STATE, seq: 6, transport: { state: 'paused', id: 1, loaded: true }, positionMs: 600 });
    expect(store.isPlaying).toBe(false);
    expect(store.positionMs).toBe(700);
    pushPos({ seq: 6, positionMs: 650 }); // older than the newest position: still dropped
    expect(store.positionMs).toBe(700);
  });
});

describe('init and a late getState', () => {
  it('does not replace a state that was pushed while the answer was on its way', async () => {
    let pushState: (s: PlayerStateDto) => void = () => {};
    let answer: ((s: PlayerStateDto) => void) | null = null;
    const backend = {
      onState: async (cb: (s: PlayerStateDto) => void) => ((pushState = cb), () => {}),
      onPosition: async () => () => {},
      onQuality: async () => () => {},
      onShape: async () => () => {},
      getState: () => new Promise<PlayerStateDto>((resolve) => (answer = resolve)),
      devCatalog: async () => [],
    } as unknown as Backend;
    const store = new PlayerStore();
    const started = store.init(backend);
    await vi.waitFor(() => expect(answer).not.toBe(null)); // init is now waiting for getState
    pushState({ ...EMPTY_STATE, seq: 9, positionMs: 900 });
    answer!({ ...EMPTY_STATE, seq: 4, positionMs: 400 }); // read before the push, delivered after it
    await started;
    expect(store.positionMs).toBe(900);
  });
});
