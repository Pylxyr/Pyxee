import type { AlbumPageDto } from './bindings/AlbumPageDto';
import type { AlbumsDto } from './bindings/AlbumsDto';
import type { ArtistsDto } from './bindings/ArtistsDto';
import { artistGroups } from './artist-groups';
import type { ChartsDto } from './bindings/ChartsDto';
import type { CoverRefreshDto } from './bindings/CoverRefreshDto';
import type { ArtistDto } from './bindings/ArtistDto';
import type { ExploreShelfDto } from './bindings/ExploreShelfDto';
import type { GenreDto } from './bindings/GenreDto';
import type { AddResultDto } from './bindings/AddResultDto';
import type { HistoryItemDto } from './bindings/HistoryItemDto';
import type { HomeDto } from './bindings/HomeDto';
import type { SmartListDto } from './bindings/SmartListDto';
import type { SavedReleaseDto } from './bindings/SavedReleaseDto';
import type { RankedDto } from './bindings/RankedDto';
import type { ReviewDto } from './bindings/ReviewDto';
import type { LibrarySnapshotDto } from './bindings/LibrarySnapshotDto';
import type { AudioCacheDto } from './bindings/AudioCacheDto';
import type { OfflineDto } from './bindings/OfflineDto';
import type { LocalLibraryDto } from './bindings/LocalLibraryDto';
import type { PlaylistDto } from './bindings/PlaylistDto';
import type { PlaylistEntryDto } from './bindings/PlaylistEntryDto';
import type { PlaylistSnapshotDto } from './bindings/PlaylistSnapshotDto';
import type { RemovedEntryDto } from './bindings/RemovedEntryDto';
import type { TrackDto } from './bindings/TrackDto';
import type { BackupSummaryDto } from './bindings/BackupSummaryDto';
import type { LibraryBackend } from './backend';
import { albumGroups, type DeviceSong, type SavedSong } from './album-groups';

const NAME_ERROR = 'Playlist names must be 1 to 100 characters.';
const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;

/** What a chosen folder holds in the mock: the same few songs, so the page can be tried in a browser. */
const MOCK_LOCAL: TrackDto[] = [
  { key: 'file:C:\\Music\\Lowtide\\01 Neon Harbor.flac', title: 'Neon Harbor', artist: 'Lowtide', durationMs: 214_000, thumbnail: null, album: { title: 'Tidal Lines' } },
  { key: 'file:C:\\Music\\Lowtide\\02 Paper Planes.flac', title: 'Paper Planes', artist: 'Lowtide', durationMs: 187_000, thumbnail: null, album: { title: 'Tidal Lines' } },
  { key: 'file:C:\\Music\\Ember\\Slow Burn.mp3', title: 'Slow Burn', artist: 'Ember', durationMs: 242_000, thumbnail: null },
];

/** The demo folder's songs as the grouping reads them (their tags name no album artist, track or year). */
const MOCK_DEVICE: DeviceSong[] = MOCK_LOCAL.map((track) => ({
  track,
  path: track.key.slice('file:'.length),
  album: track.album?.title ?? '',
  albumArtist: '',
  discNo: null,
  trackNo: null,
  year: null,
  modified: 1_700_000_000,
}));

interface Pl { id: number; name: string; createdAt: number; updatedAt: number; entries: PlaylistEntryDto[] }

/** A backup file of the demo: the whole library as it was, and when. */
export interface MockBackup { name: string; madeAt: number; liked: TrackDto[]; playlists: Pl[]; history: HistoryItemDto[]; releases: SavedReleaseDto[] }

/** A title or name as the mock compares songs (`pyxee_core::recording`, in short): lower case, words only, no brackets. */
const plain = (text: string): string =>
  text.replace(/[([][^)\]]*[)\]]/g, ' ').toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean).join(' ');
/** Whether two listings look like the same recording: the same plain title, by artists that name each other. */
function sameRecording(a: TrackDto, b: TrackDto): boolean {
  const read = (t: TrackDto): [string, string][] => {
    const out: [string, string][] = [[plain(t.title), plain(t.artist)]];
    const dash = t.title.indexOf(' - ');
    if (dash > 0) out.push([plain(t.title.slice(dash + 3)), plain(t.title.slice(0, dash))]);
    return out.filter(([x, y]) => x && y);
  };
  return read(a).some(([ta, aa]) => read(b).some(([tb, ab]) => ta === tb && (aa.includes(ab) || ab.includes(aa))));
}

/**
 * In-memory stand-in for the Rust library (browser dev and tests). It follows the same rules as
 * `pyxee-library`: names are trimmed and limited, adding skips songs already present, delete / remove /
 * clear return what is needed to undo them. Rust is the source of truth; keep this in step with it.
 */
/** The system the mock plays (`?os=android` in the address previews the phone). */
function mockOs(): string {
  return typeof location !== 'undefined' ? (new URLSearchParams(location.search).get('os') ?? 'windows') : 'windows';
}

export class MockLibrary implements LibraryBackend {
  #liked: TrackDto[] = [];
  #playlists: Pl[] = [];
  #history: HistoryItemDto[] = [];
  /** Saved albums and playlists of YouTube Music, the most recently saved first. */
  #releases: SavedReleaseDto[] = [];
  #nextPlaylist = 1;
  #nextEntry = 1;
  #revision = 1;
  #listeners = new Set<(s: LibrarySnapshotDto) => void>();
  #now = () => Date.now();
  #localFolders: string[] = [];
  /** Android (`?os=android`): whether the phone's music may be read, and the files added from the picker. */
  #musicAccess: string | null = mockOs() === 'android' ? 'prompt' : null;
  #picked: string[] = [];
  #localRevision = 1;
  #localListeners = new Set<(s: LocalLibraryDto) => void>();

  #local(): LocalLibraryDto {
    return {
      revision: this.#localRevision,
      folders: [...this.#localFolders],
      trackCount: this.#hasLocal() ? MOCK_LOCAL.length : 0,
      scanning: false,
      unreachable: [],
      picked: [...this.#picked],
      musicAccess: this.#musicAccess,
    };
  }

  #hasLocal(): boolean {
    return this.#localFolders.length > 0 || this.#musicAccess === 'granted' || this.#picked.length > 0;
  }

  #localChanged(): LocalLibraryDto {
    this.#localRevision++;
    const s = this.#local();
    for (const cb of this.#localListeners) cb(clone(s));
    return s;
  }

  // ------------------------------------------------ backup (Settings > Library), as `library_backup.rs`
  /** The backups made (the demo has no dialogs: each is kept here, by the name it was given). */
  backups: MockBackup[] = [];
  /** The file the next restore "chooses": the last backup made unless set; null is a closed dialog. */
  restoreFile: MockBackup | null | undefined = undefined;
  #pendingRestore: MockBackup | null = null;
  #beforeRestore: MockBackup | null = null;

  #backupNow(name: string): MockBackup {
    return clone({ name, madeAt: this.#now(), liked: this.#liked, playlists: this.#playlists, history: this.#history, releases: this.#releases });
  }
  #summary(b: MockBackup): BackupSummaryDto {
    return {
      madeAt: b.madeAt,
      likes: b.liked.length,
      playlists: b.playlists.length,
      playlistSongs: b.playlists.reduce((n, p) => n + p.entries.length, 0),
      plays: b.history.length,
      savedReleases: b.releases.length,
    };
  }
  async libraryBackup(fileName: string): Promise<string | null> {
    const b = this.#backupNow(`${fileName}.json`);
    this.backups.push(b);
    const s = this.#summary(b);
    const n = (v: number, one: string) => `${v} ${v === 1 ? one : `${one}s`}`;
    return `Backed up ${n(s.likes, 'like')}, ${n(s.playlists, 'playlist')} and ${n(s.plays, 'play')} to ${b.name}.`;
  }
  async libraryRestorePick(): Promise<BackupSummaryDto | null> {
    const file = this.restoreFile === undefined ? (this.backups.at(-1) ?? null) : this.restoreFile;
    this.#pendingRestore = clone(file);
    return file ? this.#summary(file) : null;
  }
  async libraryRestoreCancel(): Promise<void> {
    this.#pendingRestore = null;
  }
  async libraryRestoreApply(): Promise<BackupSummaryDto> {
    const b = this.#pendingRestore;
    if (!b) throw 'Choose a backup to restore first.';
    this.#pendingRestore = null;
    this.#beforeRestore = this.#backupNow('library-before-restore.json');
    this.#replace(b);
    return this.#summary(b);
  }
  async libraryRestoreUndo(): Promise<void> {
    const b = this.#beforeRestore;
    if (!b) throw 'There is no restore to undo.';
    this.#beforeRestore = null;
    this.#replace(b);
  }
  #replace(b: MockBackup) {
    const kept = clone(b);
    this.#liked = kept.liked;
    this.#playlists = kept.playlists;
    this.#history = kept.history;
    this.#releases = kept.releases;
    this.#nextPlaylist = Math.max(this.#nextPlaylist, ...kept.playlists.map((p) => p.id + 1));
    this.#nextEntry = Math.max(this.#nextEntry, ...kept.playlists.flatMap((p) => p.entries.map((e) => e.entryId + 1)));
    this.#changed();
  }

  #changed() {
    this.#revision++;
    const s = this.#snapshot();
    for (const cb of this.#listeners) cb(clone(s));
    if (this.#offline.length > 0) this.emitOffline();
  }

  #snapshot(): LibrarySnapshotDto {
    return {
      revision: this.#revision,
      likedKeys: this.#liked.map((t) => t.key),
      playlists: [...this.#playlists]
        .sort((a, b) => b.updatedAt - a.updatedAt || b.id - a.id)
        .map((p) => ({ id: p.id, name: p.name, trackCount: p.entries.length, updatedAt: p.updatedAt, thumbnail: p.entries[0]?.track.thumbnail ?? null })),
      historyCount: this.#history.length,
      savedReleases: clone(this.#releases),
      error: null,
    };
  }

  #pl(id: number): Pl {
    const p = this.#playlists.find((x) => x.id === id);
    if (!p) throw 'That playlist no longer exists.';
    return p;
  }

  static #name(name: string): string {
    const n = name.trim();
    if (!n || [...n].length > 100) throw NAME_ERROR;
    return n;
  }

  /** Called by the mock player when a song has really been listened to. */
  recordPlay(track: TrackDto) {
    this.#history.unshift({ track: clone(track), playedAt: this.#now() });
    this.#changed();
  }

  async getLibrary() { return clone(this.#snapshot()); }
  async onLibrary(cb: (s: LibrarySnapshotDto) => void) {
    this.#listeners.add(cb);
    return () => void this.#listeners.delete(cb);
  }

  async setLiked(track: TrackDto, liked: boolean) {
    const has = this.#liked.some((t) => t.key === track.key);
    if (liked && !has) this.#liked.unshift(clone(track));
    else if (!liked && has) this.#liked = this.#liked.filter((t) => t.key !== track.key);
    else return;
    this.#changed();
  }
  async likedGet() { return clone(this.#liked); }

  async localGet() { return this.#local(); }
  async onLocal(cb: (s: LocalLibraryDto) => void) {
    this.#localListeners.add(cb);
    return () => { this.#localListeners.delete(cb); };
  }
  async localTracks(query: string) {
    if (!this.#hasLocal()) return [];
    const q = query.trim().toLowerCase();
    return clone(MOCK_LOCAL.filter((t) => !q || t.title.toLowerCase().includes(q) || t.artist.toLowerCase().includes(q)));
  }
  async localAddFolder() {
    this.#localFolders.push(this.#localFolders.length === 0 ? 'C:\\Music' : `C:\\Music ${this.#localFolders.length + 1}`);
    return this.#localChanged();
  }
  async localRemoveFolder(folder: string) {
    this.#localFolders = this.#localFolders.filter((f) => f !== folder);
    return this.#localChanged();
  }
  async localRescan() { return this.#localChanged(); }
  async localAllowMusic() {
    this.#musicAccess = 'granted';
    return this.#localChanged();
  }
  async localAddFiles() {
    this.#picked.push(`content://com.android.externalstorage.documents/document/primary%3ADownload%2Fsong-${this.#picked.length + 1}.mp3`);
    return this.#localChanged();
  }
  async localRemoveFile(path: string) {
    this.#picked = this.#picked.filter((p) => p !== path);
    return this.#localChanged();
  }

  #cache: AudioCacheDto = { songs: 12, usedMb: 58, limitMb: 1024 };
  async audioCacheGet() { return { ...this.#cache }; }
  async audioCacheSetLimit(limitMb: number) {
    this.#cache = limitMb === 0 ? { songs: 0, usedMb: 0, limitMb } : { ...this.#cache, limitMb, usedMb: Math.min(this.#cache.usedMb, limitMb) };
    this.emitOffline();
    return { ...this.#cache };
  }
  async audioCacheClear() {
    this.#cache = { ...this.#cache, songs: 0, usedMb: 0 };
    return { ...this.#cache };
  }

  // Lists kept offline (every song but the files on this device, as the app keeps only streamed songs): the demo has
  // no network to download from, so every song of a kept list counts as kept at once
  // unless `offlinePending` holds it back (tests and screenshots set it to show a download under way).
  #offline: string[] = [];
  #offlineListeners = new Set<(s: OfflineDto) => void>();
  /** Songs (keys) not downloaded yet; while there are any of a kept list, it reads as downloading. */
  offlinePending = new Set<string>();
  #offlineStatus(): OfflineDto {
    const keyed = (list: string): TrackDto[] | null => {
      if (list === 'liked') return this.#liked;
      const p = this.#playlists.find((x) => `playlist:${x.id}` === list);
      return p ? p.entries.map((e) => e.track) : null;
    };
    this.#offline = this.#offline.filter((l) => keyed(l) !== null);
    const lists = this.#offline.map((list) => {
      const keys = [...new Set(keyed(list)!.map((t) => t.key).filter((k) => !/^(file|content):/.test(k)))];
      return { list, songs: keys.length, kept: keys.filter((k) => !this.offlinePending.has(k)).length };
    });
    const waiting = this.#cache.limitMb > 0 && lists.some((l) => l.kept < l.songs);
    const current = waiting ? ([...this.#liked, ...this.#playlists.flatMap((p) => p.entries.map((e) => e.track))].find((t) => this.offlinePending.has(t.key))?.title ?? null) : null;
    return { lists, state: this.#cache.limitMb === 0 && lists.length > 0 ? 'cacheOff' : waiting ? 'downloading' : 'ready', current, failed: 0 };
  }
  async offlineGet() { return this.#offlineStatus(); }
  async offlineKeep(list: string, keep: boolean) {
    if (!/^(liked|playlist:[1-9]\d*)$/.test(list)) throw 'That list cannot be kept offline.';
    this.#offline = keep ? [...new Set([...this.#offline, list])] : this.#offline.filter((l) => l !== list);
    this.emitOffline();
    return this.#offlineStatus();
  }
  async onOffline(cb: (s: OfflineDto) => void) {
    this.#offlineListeners.add(cb);
    return () => void this.#offlineListeners.delete(cb);
  }
  /** Tells the window how far keeping the lists has got (after a change to `offlinePending`, say). */
  emitOffline() {
    const s = this.#offlineStatus();
    for (const cb of this.#offlineListeners) cb(clone(s));
  }
  async localMissing(keys: string[]) { return keys.filter((k) => k.includes('missing')); }

  async playlistCreate(name: string, tracks: TrackDto[]) {
    const n = MockLibrary.#name(name);
    const now = this.#now();
    const id = this.#nextPlaylist++;
    this.#playlists.push({ id, name: n, createdAt: now, updatedAt: now, entries: tracks.map((t) => ({ entryId: this.#nextEntry++, track: clone(t), addedAt: now })) });
    this.#changed();
    return id;
  }
  async playlistRename(id: number, name: string) {
    const p = this.#pl(id);
    p.name = MockLibrary.#name(name);
    p.updatedAt = this.#now();
    this.#changed();
  }
  async playlistDelete(id: number): Promise<PlaylistSnapshotDto> {
    const p = this.#pl(id);
    this.#playlists = this.#playlists.filter((x) => x.id !== id);
    this.#changed();
    return { id: p.id, name: p.name, createdAt: p.createdAt, updatedAt: p.updatedAt, entries: clone(p.entries) };
  }
  async playlistRestore(s: PlaylistSnapshotDto) {
    this.#playlists.push({ id: s.id, name: s.name, createdAt: s.createdAt, updatedAt: s.updatedAt, entries: clone(s.entries) });
    this.#changed();
  }
  async playlistAdd(id: number, tracks: TrackDto[]): Promise<AddResultDto> {
    const p = this.#pl(id);
    const present = new Set(p.entries.map((e) => e.track.key));
    let added = 0, skipped = 0;
    const versions: string[] = [];
    const now = this.#now();
    for (const t of tracks) {
      if (present.has(t.key)) { skipped++; continue; }
      if (p.entries.some((e) => sameRecording(e.track, t))) versions.push(t.title);
      present.add(t.key);
      p.entries.push({ entryId: this.#nextEntry++, track: clone(t), addedAt: now });
      added++;
    }
    p.updatedAt = now;
    this.#changed();
    return { added, skipped, versions };
  }
  async playlistGet(id: number): Promise<PlaylistDto> { return clone(this.#pl(id)); }
  async playlistRemoveEntry(entryId: number): Promise<RemovedEntryDto> {
    const p = this.#playlists.find((x) => x.entries.some((e) => e.entryId === entryId));
    if (!p) throw 'That playlist entry no longer exists.';
    const position = p.entries.findIndex((e) => e.entryId === entryId);
    const [e] = p.entries.splice(position, 1);
    p.updatedAt = this.#now();
    this.#changed();
    return { playlistId: p.id, entryId, position, track: e!.track, addedAt: e!.addedAt };
  }
  async playlistRestoreEntry(r: RemovedEntryDto) {
    const p = this.#pl(r.playlistId);
    // Its own id back, unless another entry has it by now.
    const taken = this.#playlists.some((x) => x.entries.some((e) => e.entryId === r.entryId));
    const entryId = taken ? this.#nextEntry++ : r.entryId;
    p.entries.splice(Math.min(r.position, p.entries.length), 0, { entryId, track: clone(r.track), addedAt: r.addedAt });
    p.updatedAt = this.#now();
    this.#changed();
    return entryId;
  }
  /** As `remove_entries`: all or none, each saying the place it had when it went. */
  async playlistRemoveEntries(entryIds: number[]): Promise<RemovedEntryDto[]> {
    if (!entryIds.every((id) => this.#playlists.some((x) => x.entries.some((e) => e.entryId === id)))) throw 'That playlist entry no longer exists.';
    const out: RemovedEntryDto[] = [];
    for (const id of entryIds) out.push(await this.playlistRemoveEntry(id));
    return out;
  }
  /** Puts them back the last first, so each lands in its old place. */
  async playlistRestoreEntries(removed: RemovedEntryDto[]): Promise<number[]> {
    const ids: number[] = [];
    for (const r of [...removed].reverse()) ids.unshift(await this.playlistRestoreEntry(r));
    return ids;
  }
  async playlistMoveEntry(entryId: number, to: number) {
    const p = this.#playlists.find((x) => x.entries.some((e) => e.entryId === entryId));
    if (!p) throw 'That playlist entry no longer exists.';
    const from = p.entries.findIndex((e) => e.entryId === entryId);
    const [e] = p.entries.splice(from, 1);
    p.entries.splice(Math.min(to, p.entries.length), 0, e!);
    p.updatedAt = this.#now();
    this.#changed();
  }

  async playlistSetOrder(id: number, entryIds: number[]): Promise<number[]> {
    const p = this.#pl(id);
    const before = p.entries.map((e) => e.entryId);
    const byId = new Map(p.entries.map((e) => [e.entryId, e]));
    const order = [...new Set([...entryIds, ...before])].filter((e) => byId.has(e));
    p.entries = order.map((e) => byId.get(e)!);
    p.updatedAt = this.#now();
    this.#changed();
    return before;
  }

  /** The mock's songs (demo songs, standing in for YouTube ones) already carry their covers: each is checked, none changes. */
  async libraryRefreshCovers(): Promise<CoverRefreshDto> {
    const keys = new Set<string>();
    for (const t of this.#liked) keys.add(t.key);
    for (const h of this.#history) keys.add(h.track.key);
    for (const p of this.#playlists) for (const e of p.entries) keys.add(e.track.key);
    return { checked: [...keys].filter((k) => !k.startsWith('file:')).length, updated: 0, albums: 0, stopped: null };
  }

  /** The saved songs (liked, then those in playlists), each once, the newest first. */
  #saved(): TrackDto[] {
    const seen = new Set<string>();
    const all = [...this.#liked, ...[...this.#playlists].reverse().flatMap((p) => p.entries.map((e) => e.track))];
    return all.filter((t) => !seen.has(t.key) && seen.add(t.key));
  }
  /** The saved songs as albums are worked out from them: the newest first, each counted as added in that order. */
  #albums() {
    const saved: SavedSong[] = this.#saved().map((track, i) => ({ track, addedAt: 1_800_000_000_000 - i }));
    return albumGroups(saved, this.#hasLocal() ? MOCK_DEVICE : []);
  }
  async libraryAlbums(): Promise<AlbumsDto> {
    const { albums, withoutAlbum } = this.#albums();
    return clone({ albums: albums.map((g) => g.summary), withoutAlbum });
  }
  async libraryArtists(): Promise<ArtistsDto> {
    const saved: SavedSong[] = this.#saved().map((track, i) => ({ track, addedAt: 1_800_000_000_000 - i }));
    return clone({ artists: artistGroups(saved, this.#hasLocal() ? MOCK_DEVICE : []) });
  }
  async libraryAlbum(key: string): Promise<AlbumPageDto | null> {
    const g = this.#albums().albums.find((x) => x.summary.key === key);
    return g ? clone({ album: g.summary, tracks: g.tracks }) : null;
  }
  /** The demo plays a demo album's songs as its release (`MPREb_demoN` -> `OLAK5uy_demoN`); others are not found. */
  async albumPlaylist(_title: string, _artist: string, releaseId: string | null): Promise<string | null> {
    return releaseId?.startsWith('MPREb_') ? `OLAK5uy_${releaseId.slice(6)}` : null;
  }
  async historyGet(limit: number) { return clone(this.#history.slice(0, limit)); }
  async historyClear() {
    const all = this.#history;
    this.#history = [];
    this.#changed();
    return clone(all);
  }
  async historyRemove(key: string) {
    const removed = this.#history.filter((h) => h.track.key === key);
    if (removed.length > 0) {
      this.#history = this.#history.filter((h) => h.track.key !== key);
      this.#changed();
    }
    return clone(removed);
  }
  async historyRestore(items: HistoryItemDto[]) {
    this.#history = [...clone(items), ...this.#history].sort((a, b) => b.playedAt - a.playedAt);
    this.#changed();
  }

  /** Related songs: the demo backend overrides this; the bare library mock knows no catalogue. */
  async relatedGet(_key: string, _count: number): Promise<TrackDto[]> { return []; }
  /** YouTube Music's Explore shelves: the demo backend overrides this. */
  /** Genres, a genre's shelves and a playlist's songs: the demo backend overrides these. */
  async genresGet(): Promise<GenreDto[]> { return []; }
  async genreGet(_params: string): Promise<ExploreShelfDto[]> { return []; }
  async playlistTracksGet(_id: string): Promise<TrackDto[]> { return []; }
  async chartsGet(_country: string | null): Promise<ChartsDto> { return { country: null, countries: [], shelves: [] }; }
  async stationGet(_id: string, _count: number): Promise<TrackDto[]> { return []; }
  async artistGet(_id: string): Promise<ArtistDto> { throw { kind: 'other', message: 'No artist pages here' }; }
  async artistFind(_name: string): Promise<string | null> { return null; }
  /** The lists made from listening, by the rules of `Library::smart_list` (the same counts, ages and orders). */
  async smartListsGet(): Promise<SmartListDto[]> {
    const now = this.#now();
    const plays = new Map<string, { track: TrackDto; n: number; last: number }>();
    for (const h of this.#history) {
      const p = plays.get(h.track.key) ?? { track: h.track, n: 0, last: -Infinity };
      p.n++;
      p.last = Math.max(p.last, h.playedAt);
      plays.set(h.track.key, p);
    }
    const byPlays = (keep: (p: { n: number; last: number }) => boolean) =>
      [...plays.values()].filter(keep).sort((a, b) => b.n - a.n || b.last - a.last).map((p) => p.track);
    const lists: SmartListDto[] = [
      { id: 'mostPlayed', tracks: byPlays((p) => p.n >= 2) },
      { id: 'recentlyAdded', tracks: this.#saved() },
      { id: 'likedUnplayed', tracks: this.#liked.filter((t) => !plays.has(t.key)) },
      { id: 'forgotten', tracks: byPlays((p) => p.n >= 3 && p.last < now - 182 * 86_400_000) },
    ];
    return clone(lists.map((l) => ({ ...l, tracks: l.tracks.slice(0, 100) })));
  }
  /** As `save_release`: a playlist id only, each once (saving again refreshes its words, keeps its time), text cut at 300. */
  async releaseSave(r: { id: string; title: string; artist: string; subtitle: string; thumbnail: string | null }): Promise<boolean> {
    return this.releaseRestore({ ...r, savedAt: this.#now() });
  }
  async releaseRestore(r: SavedReleaseDto): Promise<boolean> {
    if (!/^[A-Za-z0-9_-]+$/.test(r.id)) throw 'That is not an album or playlist of YouTube Music.';
    if (!r.title.trim()) throw NAME_ERROR;
    const cut = (t: string) => [...t.trim()].slice(0, 300).join('');
    const old = this.#releases.find((x) => x.id === r.id);
    const kept = { id: r.id, title: cut(r.title), artist: cut(r.artist), subtitle: cut(r.subtitle), thumbnail: r.thumbnail ?? old?.thumbnail ?? null, savedAt: old?.savedAt ?? r.savedAt };
    this.#releases = [kept, ...this.#releases.filter((x) => x.id !== r.id)].sort((a, b) => b.savedAt - a.savedAt || (a.id < b.id ? -1 : 1));
    this.#changed();
    return !old;
  }
  async releaseForget(id: string): Promise<SavedReleaseDto | null> {
    const gone = this.#releases.find((x) => x.id === id) ?? null;
    if (gone) {
      this.#releases = this.#releases.filter((x) => x.id !== id);
      this.#changed();
    }
    return clone(gone);
  }

  /** The review by the rules of `Library::review`: the same grouping, ranking and ties. */
  async reviewGet(bounds: number[]): Promise<ReviewDto> {
    const from = bounds[0] ?? 0, to = bounds.at(-1) ?? 0;
    const inSpan = this.#history.filter((h) => h.playedAt >= from && h.playedAt < to).sort((a, b) => a.playedAt - b.playedAt);
    const stretches = bounds.slice(1).map(() => ({ plays: 0, listenedMs: 0 }));
    const songs = new Map<string, { track: TrackDto; plays: number }>();
    let listenedMs = 0;
    for (const h of inSpan) {
      const ms = h.track.durationMs ?? 0;
      listenedMs += ms;
      const s = stretches[bounds.filter((b) => b <= h.playedAt).length - 1];
      if (s) { s.plays++; s.listenedMs += ms; }
      const song = songs.get(h.track.key) ?? songs.set(h.track.key, { track: h.track, plays: 0 }).get(h.track.key)!;
      song.plays++;
    }
    const rank = (group: (t: TrackDto) => [string, string] | null): RankedDto[] => {
      const groups = new Map<string, RankedDto & { best: number }>();
      for (const { track, plays } of songs.values()) {
        const g = group(track);
        if (!g) continue;
        const r = groups.get(g[0]);
        if (!r) groups.set(g[0], { name: g[1], track, plays, best: plays });
        else {
          r.plays += plays;
          if (plays > r.best) { r.best = plays; r.track = track; }
        }
      }
      return [...groups.values()].sort((a, b) => b.plays - a.plays).slice(0, 10).map(({ best: _, ...r }) => r);
    };
    const known = (a: string) => a.trim() !== '' && a.trim().toLowerCase() !== 'unknown artist';
    return clone({
      plays: inSpan.length,
      listenedMs,
      songs: songs.size,
      topSongs: rank((t) => [t.key, t.title]),
      topArtists: rank((t) => (known(t.artist) ? [t.artist.trim().toLowerCase(), t.artist.trim()] : null)),
      topAlbums: rank((t) => (t.album?.title.trim() ? [t.album.id ?? `${t.album.title.trim().toLowerCase()}\u001f${t.artist.trim().toLowerCase()}`, t.album.title.trim()] : null)),
      stretches,
      firstPlay: this.#history.length ? Math.min(...this.#history.map((h) => h.playedAt)) : null,
    });
  }
  async homeGet(): Promise<HomeDto> {
    const counts = new Map<string, { track: TrackDto; plays: number }>();
    for (const h of this.#history) {
      const e = counts.get(h.track.key) ?? { track: h.track, plays: 0 };
      e.plays++;
      counts.set(h.track.key, e);
    }
    for (const t of this.#liked) if (!counts.has(t.key)) counts.set(t.key, { track: t, plays: 0 });
    const liked = new Set(this.#liked.map((t) => t.key));
    const quickPicks = [...counts.values()]
      .map((e) => ({ ...e, score: e.plays * 2 + (liked.has(e.track.key) ? 6 : 0) }))
      .sort((a, b) => b.score - a.score)
      .slice(0, 12)
      .map((e) => e.track);
    const seen = new Set<string>();
    const recent = this.#history.filter((h) => !seen.has(h.track.key) && seen.add(h.track.key)).slice(0, 12).map((h) => h.track);
    return clone({ quickPicks, recent, likedCount: this.#liked.length });
  }
}
