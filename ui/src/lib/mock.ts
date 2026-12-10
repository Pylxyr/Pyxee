import type { NetworkDto } from './backend';
import type { WindowTint } from './color';
import type { Backend } from './backend';
import { MockLibrary } from './mock-library';
import { artistNames } from './featured';
import type { CommandDto } from './bindings/CommandDto';
import type { EntryDto } from './bindings/EntryDto';
import type { PlayerStateDto } from './bindings/PlayerStateDto';
import type { QualityDto } from './bindings/QualityDto';
import type { ShapeDto } from './bindings/ShapeDto';
import type { PerfReportDto } from './bindings/PerfReportDto';
import type { PositionDto } from './bindings/PositionDto';
import type { ImportedPlaylistDto } from './bindings/ImportedPlaylistDto';
import type { VideoStreamDto } from './bindings/VideoStreamDto';
import type { BackdropVideoDto } from './bindings/BackdropVideoDto';
import type { ProgressDto } from './bindings/ProgressDto';
import type { TrackDto } from './bindings/TrackDto';
import type { WindowInfoDto } from './bindings/WindowInfoDto';
import type { LyricsDto } from './bindings/LyricsDto';
import type { EqDto } from './bindings/EqDto';
import type { TuneDto } from './bindings/TuneDto';
import type { SponsorBlockDto } from './bindings/SponsorBlockDto';
import type { ShellSettingsDto } from './bindings/ShellSettingsDto';
import type { SleepSettingDto } from './bindings/SleepSettingDto';
import type { SleepStateDto } from './bindings/SleepStateDto';
import type { SleepStatusDto } from './bindings/SleepStatusDto';
import type { ArtistDto } from './bindings/ArtistDto';
import type { ExploreShelfDto } from './bindings/ExploreShelfDto';
import type { GenreDto } from './bindings/GenreDto';
import type { ChartsDto } from './bindings/ChartsDto';
import type { SpotifyPlaylistDto } from './bindings/SpotifyPlaylistDto';
import type { SpotifyStatusDto } from './bindings/SpotifyStatusDto';
import type { FilterInfoDto } from './bindings/FilterInfoDto';
import type { SearchFilterDto } from './bindings/SearchFilterDto';
import type { SearchItemDto } from './bindings/SearchItemDto';
import type { SearchResponseDto } from './bindings/SearchResponseDto';
import type { AppUpdateDto } from './bindings/AppUpdateDto';
import type { YtdlpUpdateDto } from './bindings/YtdlpUpdateDto';

/** JSON round trip, like the real IPC boundary. (structuredClone rejects Svelte's reactive proxies.) */
const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;

/** A square picture for demo track `i`: two soft colour blobs on a gradient, as a data URI (nothing to fetch). */
function demoCover(i: number): string {
  const h = (i * 47 + 20) % 360;
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" width="480" height="480" viewBox="0 0 480 480">` +
    `<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="hsl(${h} 70% 38%)"/>` +
    `<stop offset="1" stop-color="hsl(${(h + 70) % 360} 75% 22%)"/></linearGradient></defs>` +
    `<rect width="480" height="480" fill="url(#g)"/>` +
    `<circle cx="${140 + (i % 3) * 70}" cy="170" r="120" fill="hsl(${(h + 150) % 360} 80% 60%)" fill-opacity=".55"/>` +
    `<circle cx="330" cy="${300 + (i % 2) * 40}" r="95" fill="hsl(${(h + 30) % 360} 90% 70%)" fill-opacity=".45"/></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** The albums of the demo songs. */
const DEMO_ALBUMS = ['Harbor Nights', 'Paper Weather', 'Slow Orbit', 'Static Bloom', 'Glass Rooms'];

export const DEMO_TRACKS: TrackDto[] = [
  ['Neon Harbor', 'Lowtide', 38],
  ['Paper Planes', 'Alma Vey', 31],
  ['Slow Orbit', 'Kestrel Hall', 36],
  ['Golden Hour Static', 'Marlow', 29],
  ['Glass Rooms', 'Nova Fen', 34],
  ['Afterimage', 'Dune Choir', 40],
  ['Low Light Parade', 'Wren & Co.', 27],
  ['Salt and Signal', 'Harbor Lines', 33],
].map(([title, artist, secs], i) => ({
  key: `demo:${i}`,
  title: title as string,
  artist: artist as string,
  durationMs: (secs as number) * 1000,
  thumbnail: demoCover(i),
  // Most demo songs name their album, as YouTube's do (two share one); the last two do not, as some saved songs.
  ...(i < 6 ? { album: { title: DEMO_ALBUMS[Math.min(i, 4)]!, id: `MPREb_demo${Math.min(i, 4)}` } } : {}),
}));

/**
 * `?len=210` on the page's address makes every demo song that many seconds long. The built-in ones are 27-40 s, so a bar
 * moves 10 times faster than for a real song of 3-4 minutes: use this when measuring anything that follows the position.
 */
{
  const len = typeof location !== 'undefined' ? Number(new URLSearchParams(location.search).get('len')) : 0;
  if (len >= 10 && len <= 7200) for (const t of DEMO_TRACKS) t.durationMs = Math.round(len * 1000);
}

/**
 * Browser/test stand-in for the Rust backend. It models just enough of the real state machine
 * (loading -> audible, gapless advance, queue edits, undo) to develop and test the UI without Tauri.
 * The real behaviour lives in `pyxee-core`; do not add features here that core does not have.
 */
export class MockBackend extends MockLibrary implements Backend {
  #s: PlayerStateDto = {
    seq: 0, transport: { state: 'idle' }, audible: null, loading: null, positionMs: 0, repeat: 'off',
    shuffle: false, autoplay: true, canUndo: false, queue: [], current: null, upcoming: [],
    revival: null,
  };
  #next = 1;
  #listeners = new Set<(s: PlayerStateDto) => void>();
  #positionListeners = new Set<(p: PositionDto) => void>();
  /** The last full state's content without `seq` and `positionMs`: a state that only differs in those is sent light. */
  #lastKey = '';
  #loadMs = 0;
  #undo: ({ entry: EntryDto; index: number } | { cleared: EntryDto[]; current: number | null })[] = [];
  #timer: ReturnType<typeof setInterval> | null = null;
  /** Simulated search latency (ms); tests set it to 0. */
  searchLatencyMs = 350;
  #listenedMs = 0;
  #counted = false;

  constructor() {
    super();
    // `?home` on the page's address gives the standalone demo a listening history and a few likes, so Home shows its full layout.
    if (typeof location !== 'undefined' && /[?&]home\b/.test(location.search)) {
      // `?home=many` plays all eight, so the tiles and the shelf under them both show.
      const played = /[?&]home=many/.test(location.search) ? 8 : 5;
      for (const t of DEMO_TRACKS.slice(0, played).reverse()) this.recordPlay(t);
      // Liked but not played lately: these fill "Tune in", which leaves out what "Recently played" already shows.
      for (const t of DEMO_TRACKS.slice(4, 8)) void this.setLiked(t, true);
    }
    // `?year` gives it a year of plays, month by month, so "Your year in music" can be seen with something in it.
    if (typeof location !== 'undefined' && /[?&]year\b/.test(location.search)) {
      const now = new Date();
      const plays = [];
      for (let m = 0; m <= now.getMonth(); m++) {
        const n = 4 + ((m * 7) % 11);
        for (let k = 0; k < n; k++) {
          const at = new Date(now.getFullYear(), m, 1 + (k % 27), 12).getTime();
          if (at < now.getTime()) plays.push({ track: DEMO_TRACKS[(k * k + m) % DEMO_TRACKS.length]!, playedAt: at });
        }
      }
      void this.historyRestore(plays);
    }
  }

  /** A new listen begins (also when a repeated song starts over). */
  #newListen() {
    this.#listenedMs = 0;
    this.#counted = false;
  }

  start(tickMs = 250) {
    this.#timer ??= setInterval(() => this.tick(tickMs), tickMs);
  }
  stop() {
    if (this.#timer) clearInterval(this.#timer);
    this.#timer = null;
  }

  async getState() { return clone(this.#s); }
  /** `?backdrop=mica` on the page's address makes the demo wear Windows 11's see-through surfaces, to review them in a browser. */
  async windowInfo(): Promise<WindowInfoDto> {
    const asked = typeof location !== 'undefined' ? new URLSearchParams(location.search).get('backdrop') : null;
    return { backdrop: asked === 'mica' ? 'mica' : 'none' };
  }
  /** The last window theme the UI asked for (`null` = follow the system), so tests can check it arrived. */
  windowTheme: 'dark' | 'light' | null | undefined = undefined;
  async setWindowTheme(theme: 'dark' | 'light' | null) { this.windowTheme = theme; }
  backEnabled = false;
  async setBackEnabled(enabled: boolean) { this.backEnabled = enabled; }
  haptics: string[] = [];
  async haptic(kind: 'tick' | 'confirm' | 'reject' | 'press') { this.haptics.push(kind); }
  /** The last native window tint the UI asked for (`null` = the system's), so tests can check it arrived. */
  windowTint: WindowTint | null | undefined = undefined;
  async setWindowTint(tint: WindowTint | null) { this.windowTint = tint; }
  /** The last volume the UI asked for (0-100), so tests can check it arrived. */
  volume = 100;
  async setVolume(percent: number) { this.volume = percent; }
  /** The last crossfade length the UI asked for (seconds), so tests can check it arrived. */
  crossfade = 0;
  async setCrossfade(seconds: number) { this.crossfade = seconds; }
  /** The last automix choice the UI sent. */
  automix = false;
  async setAutomix(on: boolean) { this.automix = on; }
  /** The last fetch-ahead-on-metered choice the UI sent. */
  fetchAheadOnMetered = false;
  async setFetchAheadOnMetered(on: boolean) { this.fetchAheadOnMetered = on; }
  /** A phone's network: `?metered=1` in the address previews mobile data. */
  async onNetwork(cb: (n: NetworkDto) => void) {
    if (typeof location !== 'undefined' && new URLSearchParams(location.search).get('metered') === '1') cb({ online: true, metered: true });
    return () => {};
  }
  /** The last volume levelling choice the UI sent. */
  leveling = true;
  async setLeveling(on: boolean) { this.leveling = on; }
  /** The last loudness target the UI sent. */
  levelTarget = -14;
  async setLevelTarget(lufs: number) { this.levelTarget = lufs; }
  ytdlp = false;
  async setYtdlp(on: boolean) { this.ytdlp = on; }
  /** Demo log location, and a count of how many times the folder was opened. */
  logFolderOpens = 0;
  logError: string | null = null;
  /** The demo has logging on, so the Diagnostics section can be seen; a test sets this to false to see it hidden. */
  logEnabled = true;
  async logInfo() {
    return {
      enabled: this.logEnabled,
      dir: 'C:\\Users\\you\\AppData\\Local\\dev.pyxee.app\\logs',
      file: 'C:\\Users\\you\\AppData\\Local\\dev.pyxee.app\\logs\\pyxee.log',
      error: this.logError,
    };
  }
  async openLogFolder() { this.logFolderOpens++; }
  releasePageOpens = 0;
  async openReleasePage() { this.releasePageOpens++; }
  /** `?perf` on the page's address turns the diagnostics on in the standalone demo. */
  async perfEnabled() { return typeof location !== 'undefined' && /[?&]perf\b/.test(location.search); }
  /** `?seek=pixel|glide|steps` on the page's address picks a seek-bar mode in the standalone demo (default: step). */
  async seekMode() { return typeof location !== 'undefined' ? (new URLSearchParams(location.search).get('seek') ?? 'step') : 'step'; }
  /** `?os=linux` on the page's address shows the demo as it looks on Linux (default: Windows). */
  async platform() { return typeof location !== 'undefined' ? (new URLSearchParams(location.search).get('os') ?? 'windows') : 'windows'; }
  async perfLog(report: PerfReportDto) { console.info('perf', JSON.stringify(report)); }
  /** What the update checks answer; set `updateFailure` to make any update call reject. */
  appUpdate: AppUpdateDto = { current: '0.1.0', latest: '0.1.0', available: false, notesUrl: 'https://example.test/releases', notes: '', installable: true, portable: false };
  ytdlpUpdate: YtdlpUpdateDto = { available: false, currentVersion: '2026.01.01' };
  updateFailure: string | null = null;
  updateCalls: string[] = [];
  async updateCheckApp() { this.updateCalls.push('checkApp'); if (this.updateFailure) throw this.updateFailure; return clone(this.appUpdate); }
  async updateInstallApp() { this.updateCalls.push('installApp'); if (this.updateFailure) throw this.updateFailure; }
  async updateCheckYtdlp() { this.updateCalls.push('checkYtdlp'); if (this.updateFailure) throw this.updateFailure; return clone(this.ytdlpUpdate); }
  async updateInstallYtdlp() { this.updateCalls.push('installYtdlp'); if (this.updateFailure) throw this.updateFailure; this.ytdlpUpdate = { available: false, currentVersion: '2026.10.01' }; return '2026.10.01'; }
  async onUpdateProgress() { return () => {}; }
  #importListeners = new Set<(p: ProgressDto) => void>();
  async onImportProgress(cb: (p: ProgressDto) => void) {
    this.#importListeners.add(cb);
    return () => void this.#importListeners.delete(cb);
  }
  /** Simulates the backend reporting how far an imported song list is matched. */
  emitImportProgress(p: ProgressDto) {
    for (const cb of this.#importListeners) cb(p);
  }
  #coverListeners = new Set<(p: ProgressDto) => void>();
  async onCoverProgress(cb: (p: ProgressDto) => void) {
    this.#coverListeners.add(cb);
    return () => void this.#coverListeners.delete(cb);
  }
  emitCoverProgress(p: ProgressDto) {
    for (const cb of this.#coverListeners) cb(p);
  }
  /** The demo refresh checks each saved song a moment apart, as the real one does, and says how far it is. */
  override async libraryRefreshCovers() {
    const done = await super.libraryRefreshCovers();
    const step = this.searchLatencyMs > 0 ? 120 : 0;
    for (let i = 0; i <= done.checked; i++) {
      this.emitCoverProgress({ done: i, total: done.checked });
      if (step && i < done.checked) await new Promise((r) => setTimeout(r, step));
    }
    return done;
  }
  #noticeListeners = new Set<(m: string) => void>();
  async onNotice(cb: (m: string) => void) {
    this.#noticeListeners.add(cb);
    return () => void this.#noticeListeners.delete(cb);
  }
  #qualityListeners = new Set<(q: QualityDto) => void>();
  async onQuality(cb: (q: QualityDto) => void) {
    this.#qualityListeners.add(cb);
    return () => void this.#qualityListeners.delete(cb);
  }
  #shapeListeners = new Set<(s: ShapeDto) => void>();
  async onShape(cb: (s: ShapeDto) => void) {
    this.#shapeListeners.add(cb);
    return () => void this.#shapeListeners.delete(cb);
  }
  /** Simulates the backend sending how loud an entry's song is from start to end. */
  emitShape(id: number, bins: number[]) {
    for (const cb of this.#shapeListeners) cb({ id, bins });
  }
  /** Simulates the backend saying what audio a queue entry's stream carries. */
  emitQuality(id: number, label: string) {
    for (const cb of this.#qualityListeners) cb({ id, label });
  }
  /** Simulates the backend telling the listener something (e.g. a song was skipped). */
  emitNotice(message: string) {
    for (const cb of this.#noticeListeners) cb(message);
  }
  async devCatalog() { return DEMO_TRACKS; }

  // ---- lyrics, sleep timer, shell settings (simplified stand-ins for the Rust side) ----
  /** Lyrics a test wants for a song key; otherwise demo lines every 5 s. Keys containing "nolyrics" / "instrumental" / "lyricsfail" give those answers. */
  lyricsFor = new Map<string, LyricsDto>();
  lyricsRequests: string[] = [];
  async coverBytes(): Promise<ArrayBuffer> {
    throw new Error('no cover in the demo');
  }
  async lyricsGet(track: TrackDto): Promise<LyricsDto> {
    this.lyricsRequests.push(track.key);
    const set = this.lyricsFor.get(track.key);
    if (set) return set;
    if (track.key.includes('nolyrics')) return { kind: 'notFound' };
    if (track.key.includes('instrumental')) return { kind: 'instrumental' };
    if (track.key.includes('lyricsfail')) return { kind: 'error', message: 'could not reach the lyrics service' };
    const n = Math.max(2, Math.floor(((track.durationMs ?? 40_000) - 4_000) / 5_000));
    return { kind: 'synced', lines: Array.from({ length: n }, (_, i) => ({ timeMs: 2_000 + i * 5_000, text: `${track.title}, line ${i + 1}` })) };
  }
  #sleep: SleepStatusDto | null = null;
  #stopAfter = false;
  #sleepListeners = new Set<(s: SleepStateDto) => void>();
  #emitSleep() { for (const cb of this.#sleepListeners) cb({ status: this.#sleep ? { ...this.#sleep } : null }); }
  async sleepSet(setting: SleepSettingDto) {
    this.#sleep = setting.kind === 'minutes' ? (setting.minutes > 0 ? { kind: 'minutes', remainingMs: setting.minutes * 60_000 } : null)
      : setting.kind === 'endOfTrack' ? { kind: 'endOfTrack' }
      : setting.count > 0 ? { kind: 'tracks', left: setting.count } : null;
    this.#syncStop();
    this.#emitSleep();
  }
  async sleepCancel() { this.#sleep = null; this.#syncStop(); this.#emitSleep(); }
  async sleepExtend(minutes: number) {
    if (this.#sleep?.kind === 'minutes') this.#sleep = { kind: 'minutes', remainingMs: this.#sleep.remainingMs + minutes * 60_000 };
    else if (!this.#sleep) this.#sleep = { kind: 'minutes', remainingMs: minutes * 60_000 };
    this.#emitSleep();
  }
  async sleepGet(): Promise<SleepStateDto> { return { status: this.#sleep ? { ...this.#sleep } : null }; }
  #shellListeners = new Set<(s: ShellSettingsDto) => void>();
  async onShellSettings(cb: (s: ShellSettingsDto) => void) {
    this.#shellListeners.add(cb);
    return () => void this.#shellListeners.delete(cb);
  }
  /** The tray menu's "Always on top", as the shell turns it over. */
  trayToggleOnTop() {
    this.shell = { ...this.shell, alwaysOnTop: !this.shell.alwaysOnTop };
    for (const cb of this.#shellListeners) cb({ ...this.shell });
  }
  async onSleep(cb: (s: SleepStateDto) => void) {
    this.#sleepListeners.add(cb);
    return () => void this.#sleepListeners.delete(cb);
  }
  #syncStop() { this.#stopAfter = this.#sleep?.kind === 'endOfTrack' || (this.#sleep?.kind === 'tracks' && this.#sleep.left === 1); }
  /** The sleep timer's clock, driven by `tick`. */
  #sleepTick(ms: number) {
    if (this.#sleep?.kind !== 'minutes') return;
    const remainingMs = this.#sleep.remainingMs - ms;
    if (remainingMs > 0) { this.#sleep = { kind: 'minutes', remainingMs }; this.#emitSleep(); return; }
    this.#sleep = null;
    if (this.#s.transport.state === 'playing') this.#s.transport = { state: 'paused', id: this.#s.transport.id, loaded: true };
    this.#publish();
    this.#emitSleep();
  }
  /** A song finished: count it for the sleep timer. Returns true when playback must stay stopped. */
  #sleepSongEnded(): boolean {
    if (this.#sleep?.kind === 'endOfTrack') { this.#sleep = null; this.#syncStop(); this.#emitSleep(); return true; }
    if (this.#sleep?.kind === 'tracks') {
      const left = this.#sleep.left - 1;
      this.#sleep = left > 0 ? { kind: 'tracks', left } : null;
      this.#syncStop();
      this.#emitSleep();
      return left <= 0;
    }
    return false;
  }
  shell: ShellSettingsDto = { closeToTray: false, startWithWindows: false, toastOnChange: false, trayControls: false, flyoutOnClick: true, alwaysOnTop: false, discordPresence: false, lastfmScrobbling: false, checkPrereleases: false };
  /** Set to make `shellSet` fail, to test how the UI reports it. */
  shellError: string | null = null;
  async shellGet() { return { ...this.shell }; }
  async shellSet(settings: ShellSettingsDto) {
    if (this.shellError) throw this.shellError;
    this.shell = { ...settings };
    return { ...this.shell };
  }
  /** How many times `lastfmClear` was called. */
  lastfmClears = 0;
  async lastfmClear() {
    if (this.shellError) throw this.shellError;
    this.lastfmClears++;
    this.shell = { ...this.shell, lastfmScrobbling: false };
    return { ...this.shell };
  }
  /** The song a pasted link names (the demo makes one up from the id). */
  async linkTrack(key: string): Promise<TrackDto> {
    await new Promise((r) => setTimeout(r, this.searchLatencyMs));
    if (!/^yt:[A-Za-z0-9_-]{1,64}$/.test(key)) throw { kind: 'other', message: 'That is not a link to a YouTube video.' };
    return { key, title: 'Song from a link', artist: 'Someone', durationMs: 200_000, thumbnail: null };
  }
  /** What the last `playlistExport` and `playlistImport` were asked to do (the demo has no dialogs). */
  exported: number[] = [];
  importResult: ImportedPlaylistDto | null = null;
  async playlistExport(id: number) {
    this.exported.push(id);
    return 'Saved 2 songs to Demo.json.';
  }
  async playlistImport() {
    return this.importResult;
  }
  /** Every link `playlistImportLink` was given. */
  linkImports: string[] = [];
  /**
   * The demo's link import: a YouTube or YouTube Music playlist link saves three demo songs as they are, a Deezer one
   * "finds" four (with progress, like the real matching); a Spotify link and anything else are refused as the app does.
   */
  async playlistImportLink(link: string): Promise<ImportedPlaylistDto> {
    this.linkImports.push(link);
    const text = link.trim().toLowerCase();
    let name: string;
    let songs: TrackDto[];
    if (/(youtube\.com|youtu\.be)\/.*[?&]list=/.test(text)) {
      name = 'Demo YouTube playlist';
      songs = DEMO_TRACKS.slice(0, 3);
    } else if (/deezer\.com\/([a-z]{2}\/)?playlist\/\d+/.test(text)) {
      name = 'Demo Deezer playlist';
      songs = DEMO_TRACKS.slice(0, 4);
      songs.forEach((_, i) => this.emitImportProgress({ done: i + 1, total: songs.length }));
    } else if (text.includes('spotify.')) {
      throw "Spotify does not share a playlist's songs without an account. Use From Spotify (with your own Spotify app), or export the playlist as a CSV and use Import playlist.";
    } else {
      throw 'That is not a playlist link Pyxee can read. Paste the link of a public YouTube, YouTube Music or Deezer playlist.';
    }
    const id = await this.playlistCreate(name, songs);
    return { id, name, songs: songs.length, skipped: 0, stopped: null };
  }
  /** The video behind Now Playing; `pickVideo` is what the demo's "dialog" answers. */
  backdropVideo: BackdropVideoDto | null = null;
  pickVideo: BackdropVideoDto | null = { name: 'loop.mp4', url: 'data:video/mp4;base64,' };
  async backdropVideoGet() {
    return this.backdropVideo;
  }
  async backdropVideoPick() {
    if (this.pickVideo) this.backdropVideo = this.pickVideo;
    return this.pickVideo;
  }
  async backdropVideoClear() {
    this.backdropVideo = null;
  }
  /** The music video streams the demo answers with (none: the demo has no videos), and what was asked. */
  videoStreams: VideoStreamDto[] = [];
  videoAsked: [string, number][] = [];
  async videoStreamsGet(key: string, maxHeight: number) {
    this.videoAsked.push([key, maxHeight]);
    return this.videoStreams;
  }
  /** The output devices the demo offers, and the one chosen (`null`: the system's default). */
  audioDevices = [
    { id: 'speakers', name: 'Speakers (Realtek Audio)', isDefault: true },
    { id: 'headphones', name: 'Headphones (USB DAC)', isDefault: false },
  ];
  audioDeviceId: string | null = null;
  async audioDevicesGet() {
    return { devices: this.audioDevices.map((d) => ({ ...d })), selected: this.audioDeviceId };
  }
  async audioDeviceSet(id: string | null) {
    if (id !== null && !this.audioDevices.some((d) => d.id === id)) throw 'That output device is not connected.';
    this.audioDeviceId = id;
    return this.audioDevicesGet();
  }
  eq: EqDto = { enabled: false, preamp: 0, gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] };
  /** Every `eqSet` call, with whether it asked for the settings to be saved. */
  eqCalls: { eq: EqDto; save: boolean }[] = [];
  async eqGet() { return { ...this.eq, gains: [...this.eq.gains] }; }
  async eqSet(eq: EqDto, save: boolean) {
    this.eqCalls.push({ eq: { ...eq, gains: [...eq.gains] }, save });
    this.eq = { ...eq, gains: [...eq.gains] };
    return { ...this.eq, gains: [...this.eq.gains] };
  }
  tune: TuneDto = { tempo: 1000, pitch: 0 };
  /** Every `tuneSet` call, with whether it asked for the settings to be saved. */
  tuneCalls: { tune: TuneDto; save: boolean }[] = [];
  async tuneGet() { return { ...this.tune }; }
  async tuneSet(tune: TuneDto, save: boolean) {
    this.tuneCalls.push({ tune: { ...tune }, save });
    this.tune = { ...tune };
    return { ...this.tune };
  }
  sponsorBlock: SponsorBlockDto = { enabled: false, categories: ['music_offtopic', 'sponsor', 'selfpromo', 'interaction'], apiUrl: '' };
  /** Every `sponsorBlockSet` call. */
  sponsorBlockCalls: SponsorBlockDto[] = [];
  async sponsorBlockGet() { return { ...this.sponsorBlock, categories: [...this.sponsorBlock.categories] }; }
  async sponsorBlockSet(s: SponsorBlockDto) {
    if (s.apiUrl && !/^https:\/\/[^\s?#@]+$/i.test(s.apiUrl.trim())) throw 'The server address must start with https:// and have no login, query or #.';
    this.sponsorBlockCalls.push({ ...s, categories: [...s.categories] });
    this.sponsorBlock = { ...s, apiUrl: s.apiUrl.trim().replace(/\/+$/, ''), categories: [...s.categories] };
    return { ...this.sponsorBlock, categories: [...this.sponsorBlock.categories] };
  }
  trayCalls: string[] = [];
  async flyoutHide() { this.trayCalls.push('flyoutHide'); }
  async flyoutOpenMain() { this.trayCalls.push('flyoutOpenMain'); }
  async miniToggle() { this.trayCalls.push('miniToggle'); }
  async mainShow() { this.trayCalls.push('mainShow'); }
  /** Filters this demo source pretends not to support (a search with one is refused), to test how the UI says so. */
  unsupportedFilters: SearchFilterDto[] = [];
  async searchFilters(): Promise<FilterInfoDto[]> {
    return (['all', 'songs', 'videos', 'albums', 'artists', 'playlists'] as SearchFilterDto[]).map((filter) => ({
      filter,
      supported: !this.unsupportedFilters.includes(filter),
    }));
  }
  /** Set to make `relatedGet` reject, e.g. `{ kind: 'offline', message: '...' }`. */
  relatedFailure: unknown = null;
  relatedCalls: string[] = [];
  async relatedGet(key: string, count: number): Promise<TrackDto[]> {
    this.relatedCalls.push(key);
    if (this.relatedFailure) throw this.relatedFailure;
    return DEMO_TRACKS.filter((t) => t.key !== key).slice(0, count);
  }
  /** Set to make `genresGet`, `genreGet` or `playlistTracksGet` reject, e.g. `{ kind: 'offline', message: '...' }`. */
  genreFailure: unknown = null;
  genresCalls = 0;
  genreCalls: string[] = [];
  playlistCalls: string[] = [];
  /** What `genresGet` answers: genres as YouTube Music lists them, in its order. */
  genres: GenreDto[] = [
    { title: 'Chill', params: 'p-chill' },
    { title: 'Rock', params: 'p-rock' },
    { title: 'K-Pop', params: 'p-kpop' },
    { title: 'J-Pop', params: 'p-jpop' },
    { title: 'Anime', params: 'p-anime' },
  ];
  /** `?genres=30` on the page's address lists that many genres (a real YouTube Music page has about thirty), to review a long chip row. */
  #manyGenres() {
    const n = typeof location !== 'undefined' ? Number(new URLSearchParams(location.search).get('genres')) : 0;
    if (!(n > this.genres.length)) return;
    const names = ['Dance & Electronic', 'Hip-Hop', 'Indie & Alternative', 'Jazz', 'Classical', 'R&B & Soul', 'Country', 'Metal', 'Folk', 'Latin', 'Blues', 'Reggae', 'Workout', 'Focus', 'Sleep', 'Party', 'Romance', 'Commute', 'Gaming', 'Pop', 'Ambient', 'ジャズ', '韓国ドラマ', 'Soundtracks', 'Gospel', 'Funk'];
    for (let i = this.genres.length; i < n; i++) this.genres.push({ title: names[i - 5] ?? `Genre ${i}`, params: `p-${i}` });
  }
  /** What `genreGet` answers for any genre: a playlists shelf and a songs shelf, like a genre page. */
  genreShelves: ExploreShelfDto[] = [
    {
      kind: 'playlists',
      id: 'genre-0',
      title: 'Featured playlists',
      playlists: [
        { id: 'RDdemo1', title: 'Essentials', subtitle: 'YouTube Music', thumbnail: null },
        { id: 'RDdemo2', title: 'Rising', subtitle: 'YouTube Music', thumbnail: null },
      ],
    },
    { kind: 'songs', id: 'genre-1', title: 'Top songs', tracks: DEMO_TRACKS.slice(0, 3) },
  ];
  async genresGet(): Promise<GenreDto[]> {
    this.genresCalls++;
    if (this.genreFailure) throw this.genreFailure;
    this.#manyGenres();
    return clone(this.genres);
  }
  async genreGet(params: string): Promise<ExploreShelfDto[]> {
    this.genreCalls.push(params);
    if (this.genreFailure) throw this.genreFailure;
    return clone(this.genreShelves);
  }
  /** What `artistFind` answers: an id, or null for "no such artist" (the page then falls back to a search). */
  artistFound: string | null = 'UC-demo';
  artistFailure: { kind: string; message: string } | null = null;
  artistFindCalls: string[] = [];
  artistCalls: string[] = [];
  artistPage: ArtistDto = {
    id: 'UC-demo',
    name: 'Demo Artist',
    banner: "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='1440' height='600'><defs><linearGradient id='g'><stop offset='0' stop-color='%23553c9a'/><stop offset='1' stop-color='%23ff6b5e'/></linearGradient></defs><rect width='1440' height='600' fill='url(%23g)'/></svg>",
    audience: '1.2M monthly audience',
    about: 'A demo artist.\nWith two lines of biography.',
    top: DEMO_TRACKS.slice(0, 3),
    shelves: [
      { kind: 'playlists', id: 'artist-1', title: 'Albums', playlists: [{ id: 'OLAK5uy_demo', title: 'First Album', subtitle: '2021', thumbnail: null }] },
      { kind: 'songs', id: 'artist-2', title: 'Videos', tracks: DEMO_TRACKS.slice(3, 5) },
    ],
    similar: [{ id: 'UC-other', name: 'Other Artist', subtitle: '2.8M monthly audience', thumbnail: null, station: null }],
    station: 'RDEMdemo1',
  };
  async artistFind(name: string): Promise<string | null> {
    this.artistFindCalls.push(name);
    if (this.artistFailure) throw this.artistFailure;
    return this.artistFound;
  }
  async artistGet(id: string): Promise<ArtistDto> {
    this.artistCalls.push(id);
    if (this.artistFailure) throw this.artistFailure;
    return clone({ ...this.artistPage, id });
  }
  /** Set to make `chartsGet` reject, e.g. `{ kind: 'offline', message: '...' }`. */
  chartsFailure: unknown = null;
  /** Every `chartsGet` call (`null`: the country YouTube picks). */
  chartsCalls: (string | null)[] = [];
  chartCountries = [
    { code: 'ZZ', name: 'Global' },
    { code: 'DE', name: 'Germany' },
    { code: 'JP', name: 'Japan' },
    { code: 'US', name: 'United States' },
  ];
  async chartsGet(country: string | null): Promise<ChartsDto> {
    this.chartsCalls.push(country);
    if (this.chartsFailure) throw this.chartsFailure;
    const picked = this.chartCountries.find((c) => c.code === (country ?? 'US')) ?? { code: 'ZZ', name: 'Global' };
    return clone({
      country: picked,
      countries: this.chartCountries,
      shelves: [
        {
          kind: 'playlists',
          id: 'charts-0',
          title: 'Video charts',
          playlists: [
            { id: `PLtop-${picked.code}`, title: `Top 100 Music Videos ${picked.name}`, subtitle: 'YouTube Music', thumbnail: null },
            { id: `PLtrend-${picked.code}`, title: `Trending 20 ${picked.name}`, subtitle: 'YouTube Music', thumbnail: null },
          ],
        },
        {
          kind: 'artists',
          id: 'charts-1',
          title: 'Top artists',
          artists: [
            { id: 'UC-demo', name: 'Demo Artist', subtitle: '12.4M views', thumbnail: null, station: 'RDEMdemo1' },
            { id: 'UC-other', name: 'Other Artist', subtitle: '8.1M views', thumbnail: null, station: null },
          ],
        },
      ],
    } satisfies ChartsDto);
  }
  /** Set to make `stationGet` reject. */
  stationFailure: unknown = null;
  /** Every `stationGet` call. */
  stationCalls: { id: string; count: number }[] = [];
  async stationGet(id: string, count: number): Promise<TrackDto[]> {
    this.stationCalls.push({ id, count });
    if (this.stationFailure) throw this.stationFailure;
    return DEMO_TRACKS.slice(0, Math.min(count, DEMO_TRACKS.length));
  }
  spotify: SpotifyStatusDto = { clientId: null, connected: false, signingIn: false, kept: true };
  /** Set to make `spotifyConnect`, `spotifyPlaylists` or `spotifyImport` reject with this sentence. */
  spotifyFailure: string | null = null;
  spotifyLists: SpotifyPlaylistDto[] = [
    { id: 'liked', name: 'Liked Songs', owner: 'You', total: 3, image: null },
    { id: '37i9dQZF1DXcBWIGoYBM5M', name: 'Road trip', owner: 'You', total: 2, image: null },
    { id: '1a2b3c4d5e6f7g8h9i0j', name: 'Followed mix', owner: 'Someone else', total: null, image: null },
  ];
  /** Every `spotifyImport` call. */
  spotifyImports: { id: string; name: string }[] = [];
  async spotifyStatus() { return { ...this.spotify }; }
  async spotifyConnect(clientId: string) {
    const id = clientId.trim().toLowerCase();
    if (!/^[0-9a-f]{32}$/.test(id)) throw "A client id is the 32 letters and digits that Spotify's developer dashboard shows for your app.";
    // Like the app: the id is saved before the browser opens, so a failed sign-in keeps it.
    this.spotify = { ...this.spotify, clientId: id };
    if (this.spotifyFailure) throw this.spotifyFailure;
    this.spotify = { ...this.spotify, connected: true };
    return { ...this.spotify };
  }
  async spotifyDisconnect() {
    this.spotify = { ...this.spotify, connected: false };
    return { ...this.spotify };
  }
  async spotifyPlaylists() {
    if (this.spotifyFailure) throw this.spotifyFailure;
    if (!this.spotify.connected) throw 'Connect Spotify first, in Settings > Connections.';
    return clone(this.spotifyLists);
  }
  async spotifyImport(id: string, name: string): Promise<ImportedPlaylistDto> {
    this.spotifyImports.push({ id, name });
    if (this.spotifyFailure) throw this.spotifyFailure;
    const list = this.spotifyLists.find((l) => l.id === id);
    const songs = DEMO_TRACKS.slice(0, list?.total ?? 0);
    if (songs.length === 0) throw 'That playlist has no songs Pyxee can look up.';
    songs.forEach((_, i) => this.emitImportProgress({ done: i + 1, total: songs.length }));
    const made = await this.playlistCreate(name, songs);
    return { id: made, name, songs: songs.length, skipped: 0, stopped: null };
  }
  async playlistTracksGet(id: string): Promise<TrackDto[]> {
    this.playlistCalls.push(id);
    if (this.genreFailure) throw this.genreFailure;
    return DEMO_TRACKS.slice(0, 3);
  }
  async suggest(prefix: string) {
    const p = prefix.trim().toLowerCase();
    if (!p) return [];
    return DEMO_TRACKS.flatMap((t) => [t.title, t.artist]).filter((s, i, a) => s.toLowerCase().includes(p) && a.indexOf(s) === i).slice(0, 6);
  }
  /** Demo search. Queries starting with !offline, !ratelimit or !missing simulate those failures. */
  async search(query: string, filter: SearchFilterDto): Promise<SearchResponseDto> {
    await new Promise((r) => setTimeout(r, this.searchLatencyMs));
    const q = query.trim().toLowerCase();
    if (q.startsWith('!offline')) throw { kind: 'offline', message: "You're offline, or the music service can't be reached." };
    if (q.startsWith('!ratelimit')) throw { kind: 'rateLimited', message: 'The music service is limiting requests right now. Try again in a moment.' };
    if (q.startsWith('!missing')) throw { kind: 'toolMissing', message: 'yt-dlp was not found. Check that it is installed or set its path.' };
    if (this.unsupportedFilters.includes(filter)) throw { kind: 'unsupported', message: 'This search is not supported by this source.' };
    const hits = DEMO_TRACKS.filter((t) => `${t.title} ${t.artist}`.toLowerCase().includes(q));
    let items: SearchItemDto[];
    if (filter === 'artists') {
      // Like YouTube Music, a credit of several artists finds each of them.
      const names = artistNames(q);
      const found = DEMO_TRACKS.filter((t) => hits.includes(t) || artistNames(t.artist).some((a) => names.includes(a)));
      items = [...new Set(found.map((t) => t.artist))].map((name) => ({
        type: 'artist', key: `yt-channel:UC-${name.toLowerCase().replace(/\W+/g, '-')}`, name, thumbnail: null,
      }));
    } else if (filter === 'albums') {
      items = [...new Set(hits.map((t) => t.artist))].map((artist, i) => ({
        type: 'album', key: `yt-album:OLAK5uy_demo${i}`, title: `${artist} essentials`, artist, subtitle: 'Album • 2024', thumbnail: null,
      }));
    } else if (filter === 'playlists') {
      items = hits.length ? [{ type: 'playlist', key: 'demo-playlist:1', title: `${query.trim()} mix`, uploader: 'Pyxee demo', thumbnail: null }] : [];
    } else {
      items = hits.map((track) => ({ type: 'track', track }));
    }
    return { items };
  }
  /** Like the real app: a state in which only the position moved arrives here, not through `onState`. */
  async onPosition(cb: (p: PositionDto) => void) {
    this.#positionListeners.add(cb);
    return () => void this.#positionListeners.delete(cb);
  }
  async onState(cb: (s: PlayerStateDto) => void) {
    this.#listeners.add(cb);
    return () => void this.#listeners.delete(cb);
  }

  async dispatch(c: CommandDto) {
    this.#apply(c);
    this.#publish();
  }

  /** Advances simulated time. Exposed so tests can drive it deterministically. */
  tick(ms: number) {
    this.#sleepTick(ms);
    const s = this.#s;
    if (s.transport.state === 'loading') {
      this.#loadMs -= ms;
      if (this.#loadMs <= 0) {
        this.#newListen();
        s.audible = s.transport.id; s.loading = null;
        s.transport = { state: 'playing', id: s.audible };
        this.#announceShape(s.audible);
      }
    } else if (s.transport.state === 'playing') {
      s.positionMs += ms;
      const entry = this.#entry(s.transport.id);
      const dur = entry?.track.durationMs ?? null;
      this.#listenedMs += ms;
      if (entry && !this.#counted && this.#listenedMs >= Math.min(30_000, dur ? dur / 2 : 30_000)) {
        this.#counted = true;
        this.recordPlay(entry.track);
      }
      if (dur != null && s.positionMs >= dur) this.#ended(s.transport.id);
    } else {
      return;
    }
    this.#publish();
  }

  /** A song-shaped loudness curve for the demo (quiet intro, verses, louder choruses, a fade), steady per entry id. */
  #announceShape(id: number) {
    const bins = Array.from({ length: 160 }, (_, i) => {
      const x = i / 160;
      const section = Math.floor(x * 8) % 2 === 1 ? 1 : 0.72; // alternating chorus and verse
      const intro = Math.min(1, 0.35 + x * 6);
      const outro = Math.min(1, (1 - x) * 8);
      const wobble = 0.82 + 0.18 * Math.sin(i * 1.7 + id * 2.3) * Math.cos(i * 0.31 + id);
      return Math.round(255 * Math.min(1, section * intro * outro * wobble));
    });
    this.emitShape(id, bins);
  }

  #entry(id: number | null) { return this.#s.queue.find((e) => e.id === id); }
  #index(id: number | null) { return this.#s.queue.findIndex((e) => e.id === id); }

  #publish() {
    const s = this.#s;
    const i = this.#index(s.current);
    s.upcoming = i < 0 ? s.queue.map((e) => e.id) : s.queue.slice(i + 1).map((e) => e.id);
    s.canUndo = this.#undo.length > 0;
    s.seq += 1;
    const key = JSON.stringify({ ...s, seq: 0, positionMs: 0 });
    if (key === this.#lastKey && this.#positionListeners.size > 0) {
      const light = { seq: s.seq, positionMs: s.positionMs };
      for (const cb of this.#positionListeners) cb(light);
      return;
    }
    this.#lastKey = key;
    const snapshot = clone(s);
    for (const cb of this.#listeners) cb(snapshot);
  }

  #load(id: number, startMs = 0) {
    const s = this.#s;
    s.current = id; s.loading = id; s.audible = null; s.positionMs = startMs;
    s.transport = { state: 'loading', id };
    this.#loadMs = 500;
  }

  #stop() {
    const s = this.#s;
    s.transport = { state: 'idle' }; s.audible = null; s.loading = null; s.positionMs = 0;
  }

  #ended(id: number) {
    const s = this.#s;
    const park = this.#sleepSongEnded();
    if (s.repeat === 'one' && !park) { s.positionMs = 0; this.#newListen(); return; }
    const i = this.#index(id);
    const next = s.queue[i + 1] ?? (s.repeat === 'all' ? s.queue[0] : undefined);
    if (!next) return this.#stop();
    if (park) {
      // The sleep timer's last song: wait, paused, on the one that would have come next.
      s.current = next.id; s.audible = null; s.positionMs = 0;
      s.transport = { state: 'paused', id: next.id, loaded: false };
      return;
    }
    // Gapless: the next track becomes audible immediately.
    this.#newListen();
    s.current = next.id; s.audible = next.id; s.positionMs = 0;
    this.#announceShape(next.id);
    s.transport = { state: 'playing', id: next.id };
  }

  #apply(c: CommandDto) {
    const s = this.#s;
    switch (c.type) {
      case 'playTracks': {
        s.queue = c.tracks.map((track) => ({ id: this.#next++, track, origin: 'user' as const }));
        this.#undo = [];
        const first = s.queue[Math.min(c.start, s.queue.length - 1)];
        if (first) this.#load(first.id);
        break;
      }
      case 'playEntry': if (this.#entry(c.id)) this.#load(c.id); break;
      case 'toggle':
        if (s.transport.state === 'playing' || s.transport.state === 'stalled') this.#apply({ type: 'pause' });
        else this.#apply({ type: 'resume' });
        break;
      case 'pause':
        if (s.transport.state === 'playing') s.transport = { state: 'paused', id: s.transport.id, loaded: true };
        break;
      case 'resume':
        if (s.transport.state === 'paused') {
          if (s.transport.loaded) s.transport = { state: 'playing', id: s.transport.id };
          else this.#load(s.transport.id, s.positionMs);
        } else if (s.transport.state === 'idle') {
          const id = s.current ?? s.queue[0]?.id;
          if (id != null) this.#load(id);
        }
        break;
      case 'next': {
        const i = this.#index(s.current);
        const next = s.queue[i + 1] ?? (s.repeat === 'all' ? s.queue[0] : undefined);
        if (next) this.#load(next.id); else this.#stop();
        break;
      }
      case 'previous': {
        const prev = s.queue[this.#index(s.current) - 1];
        if (s.positionMs > 3000 || !prev) s.positionMs = 0; else this.#load(prev.id);
        break;
      }
      case 'seek': s.positionMs = c.ms; break;
      case 'setRepeat': s.repeat = c.repeat; break;
      case 'setShuffle': s.shuffle = c.on; break;
      case 'setAutoplay': s.autoplay = c.on; break;
      case 'addToQueue': s.queue.push({ id: this.#next++, track: c.track, origin: 'user' }); break;
      case 'playNext': s.queue.splice(this.#index(s.current) + 1, 0, { id: this.#next++, track: c.track, origin: 'user' }); break;
      case 'addAllToQueue': for (const track of c.tracks) s.queue.push({ id: this.#next++, track, origin: 'user' }); break;
      case 'playAllNext': s.queue.splice(this.#index(s.current) + 1, 0, ...c.tracks.map((track) => ({ id: this.#next++, track, origin: 'user' as const }))); break;
      case 'remove': {
        const i = this.#index(c.id);
        if (i < 0) break;
        const [entry] = s.queue.splice(i, 1);
        if (entry) this.#undo.push({ entry, index: i });
        if (s.current === c.id) {
          const next = s.queue[i];
          if (next) this.#load(next.id); else { this.#stop(); s.current = null; }
        }
        break;
      }
      case 'move': {
        const i = this.#index(c.id);
        const [entry] = i < 0 ? [] : s.queue.splice(i, 1);
        if (entry) s.queue.splice(Math.min(c.to, s.queue.length), 0, entry);
        break;
      }
      case 'moveUpcoming': {
        const base = this.#index(s.current) + 1;
        const i = this.#index(c.id);
        if (i < base || c.id === s.current) break;
        const [entry] = s.queue.splice(i, 1);
        if (entry) s.queue.splice(Math.min(base + c.to, s.queue.length), 0, entry);
        break;
      }
      case 'stopAfterCurrent':
        break; // the mock keeps its own sleep-timer flag (see #syncStop)
      case 'clear':
        if (s.queue.length) this.#undo.push({ cleared: s.queue, current: s.current });
        s.queue = []; s.current = null; this.#stop();
        break;
      case 'undo': {
        const u = this.#undo.pop();
        if (u && 'cleared' in u) { s.queue = u.cleared; s.current = u.current; }
        else if (u) s.queue.splice(Math.min(u.index, s.queue.length), 0, u.entry);
        break;
      }
      case 'retry': break;
    }
  }
}
