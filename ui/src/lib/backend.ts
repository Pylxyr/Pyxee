import type { CommandDto } from './bindings/CommandDto';
import type { CoverRefreshDto } from './bindings/CoverRefreshDto';
import type { WindowTint } from './color';
import type { AddResultDto } from './bindings/AddResultDto';
import type { AudioDevicesDto } from './bindings/AudioDevicesDto';
import type { ImportedPlaylistDto } from './bindings/ImportedPlaylistDto';
import type { VideoStreamDto } from './bindings/VideoStreamDto';
import type { BackdropVideoDto } from './bindings/BackdropVideoDto';
import type { ProgressDto } from './bindings/ProgressDto';
import type { ArtistDto } from './bindings/ArtistDto';
import type { ExploreShelfDto } from './bindings/ExploreShelfDto';
import type { GenreDto } from './bindings/GenreDto';
import type { ChartsDto } from './bindings/ChartsDto';
import type { SpotifyPlaylistDto } from './bindings/SpotifyPlaylistDto';
import type { SpotifyStatusDto } from './bindings/SpotifyStatusDto';
import type { FilterInfoDto } from './bindings/FilterInfoDto';
import type { HistoryItemDto } from './bindings/HistoryItemDto';
import type { AudioCacheDto } from './bindings/AudioCacheDto';
import type { OfflineDto } from './bindings/OfflineDto';
import type { LocalLibraryDto } from './bindings/LocalLibraryDto';
import type { LogInfoDto } from './bindings/LogInfoDto';
import type { PerfReportDto } from './bindings/PerfReportDto';
import type { AppUpdateDto } from './bindings/AppUpdateDto';
import type { YtdlpUpdateDto } from './bindings/YtdlpUpdateDto';
import type { UpdateProgressDto } from './bindings/UpdateProgressDto';
import type { LyricsDto } from './bindings/LyricsDto';
import type { EqDto } from './bindings/EqDto';
import type { TuneDto } from './bindings/TuneDto';
import type { SponsorBlockDto } from './bindings/SponsorBlockDto';
import type { ShellSettingsDto } from './bindings/ShellSettingsDto';
import type { SleepSettingDto } from './bindings/SleepSettingDto';
import type { SleepStateDto } from './bindings/SleepStateDto';
import type { NoticeDto } from './bindings/NoticeDto';
import type { QualityDto } from './bindings/QualityDto';
import type { ShapeDto } from './bindings/ShapeDto';
import type { SmartListDto } from './bindings/SmartListDto';
import type { ReviewDto } from './bindings/ReviewDto';
import type { SavedReleaseDto } from './bindings/SavedReleaseDto';
import type { HomeDto } from './bindings/HomeDto';
import type { LibrarySnapshotDto } from './bindings/LibrarySnapshotDto';
import type { PlaylistDto } from './bindings/PlaylistDto';
import type { PlaylistSnapshotDto } from './bindings/PlaylistSnapshotDto';
import type { RemovedEntryDto } from './bindings/RemovedEntryDto';
import type { AlbumPageDto } from './bindings/AlbumPageDto';
import type { AlbumsDto } from './bindings/AlbumsDto';
import type { ArtistsDto } from './bindings/ArtistsDto';
import type { BackupSummaryDto } from './bindings/BackupSummaryDto';
import type { SearchErrorDto } from './bindings/SearchErrorDto';
import type { SearchFilterDto } from './bindings/SearchFilterDto';
import type { SearchResponseDto } from './bindings/SearchResponseDto';
import type { PlayerStateDto } from './bindings/PlayerStateDto';
import type { PositionDto } from './bindings/PositionDto';
import type { TrackDto } from './bindings/TrackDto';
import type { WindowInfoDto } from './bindings/WindowInfoDto';

/** Library calls. Failures reject with a plain-sentence string the UI can show as is. */
export interface LibraryBackend {
  getLibrary(): Promise<LibrarySnapshotDto>;
  onLibrary(cb: (s: LibrarySnapshotDto) => void): Promise<() => void>;
  setLiked(track: TrackDto, liked: boolean): Promise<void>;
  likedGet(): Promise<TrackDto[]>;
  playlistCreate(name: string, tracks: TrackDto[]): Promise<number>;
  playlistRename(id: number, name: string): Promise<void>;
  playlistDelete(id: number): Promise<PlaylistSnapshotDto>;
  playlistRestore(snapshot: PlaylistSnapshotDto): Promise<void>;
  playlistAdd(id: number, tracks: TrackDto[]): Promise<AddResultDto>;
  playlistGet(id: number): Promise<PlaylistDto>;
  playlistRemoveEntry(entryId: number): Promise<RemovedEntryDto>;
  playlistRestoreEntry(removed: RemovedEntryDto): Promise<number>;
  /** Removes several entries together, in this order: all, or none when one is gone. */
  playlistRemoveEntries(entryIds: number[]): Promise<RemovedEntryDto[]>;
  /** Puts back what `playlistRemoveEntries` took away, each in its old place. */
  playlistRestoreEntries(removed: RemovedEntryDto[]): Promise<number[]>;
  playlistMoveEntry(entryId: number, to: number): Promise<void>;
  /** Puts a playlist in the order given (a sort, or its Undo); resolves to the order it had. */
  playlistSetOrder(id: number, entryIds: number[]): Promise<number[]>;
  historyGet(limit: number): Promise<HistoryItemDto[]>;
  historyClear(): Promise<HistoryItemDto[]>;
  /** Gives every saved YouTube song the cover of the artist's own release, one song at a time (it can take a while). */
  libraryRefreshCovers(): Promise<CoverRefreshDto>;
  /**
   * Library's Albums: the albums of the songs on this device (from their tags) and of the saved songs (liked or in a
   * playlist; YouTube names their album), the most recently added first.
   */
  libraryAlbums(): Promise<AlbumsDto>;
  /**
   * Library's Artists: the artists of the saved songs and of the songs on this device, each artist of a shared credit on
   * its own, the one with the most songs first.
   */
  libraryArtists(): Promise<ArtistsDto>;
  /** One album of `libraryAlbums` with its songs in playing order; null when it is gone from the library. */
  libraryAlbum(key: string): Promise<AlbumPageDto | null>;
  /**
   * The playlist that plays an album whole (`OLAK5uy_...`, for the release page): read from the album's page when its id
   * is known (`releaseId`, `MPREb_...`), else found with an albums search for `title` by `artist`. Null when neither
   * finds it. Rejects with a `SearchErrorDto`.
   */
  albumPlaylist(title: string, artist: string, releaseId: string | null): Promise<string | null>;
  /** Forgets every play of one song and returns them, so Undo can restore them. */
  historyRemove(key: string): Promise<HistoryItemDto[]>;
  historyRestore(items: HistoryItemDto[]): Promise<void>;
  homeGet(): Promise<HomeDto>;
  /** Library's lists made from the listener's own listening, worked out on this device (most played, recently added, ...). */
  smartListsGet(): Promise<SmartListDto[]>;
  /** "Your year in music": the history between the first and last of `bounds` (ascending ms), with each stretch's plays. */
  reviewGet(bounds: number[]): Promise<ReviewDto>;
  /** Saves an album or playlist of YouTube Music to the library; true when it was not saved already. */
  releaseSave(release: { id: string; title: string; artist: string; subtitle: string; thumbnail: string | null }): Promise<boolean>;
  /** Takes a saved release out of the library; resolves to it, for Undo (`releaseRestore`). */
  releaseForget(id: string): Promise<SavedReleaseDto | null>;
  releaseRestore(release: SavedReleaseDto): Promise<boolean>;
  /** Songs similar to `key` (for Explore). Rejects with a `SearchErrorDto` like `search` does. */
  relatedGet(key: string, count: number): Promise<TrackDto[]>;
  /** The genres and moods of YouTube Music's "Moods & genres" page. Rejects with a `SearchErrorDto`. */
  genresGet(): Promise<GenreDto[]>;
  /** The shelves of one genre (`params` from `genresGet`): playlists and songs. Rejects with a `SearchErrorDto`. */
  genreGet(params: string): Promise<ExploreShelfDto[]>;
  /** The songs of a YouTube Music playlist (its first page), to play. Rejects with a `SearchErrorDto`. */
  playlistTracksGet(id: string): Promise<TrackDto[]>;
  /**
   * YouTube Music's charts for a country (two capital letters, `ZZ` for the world); `null` takes the one YouTube picks
   * for this connection. Rejects with a `SearchErrorDto`.
   */
  chartsGet(country: string | null): Promise<ChartsDto>;
  /**
   * The songs of a YouTube Music station: an artist's station (`ArtistDto.station`), or the radio of a playlist or
   * release (its id). At most `count`. Rejects with a `SearchErrorDto`.
   */
  stationGet(id: string, count: number): Promise<TrackDto[]>;
  /** The page of a YouTube Music artist (`id` from `artistFind` or another artist's tile). Rejects with a `SearchErrorDto`. */
  artistGet(id: string): Promise<ArtistDto>;
  /** The id of the artist called `name` among YouTube Music's song results, or null when none is by that name. */
  artistFind(name: string): Promise<string | null>;
  /** The songs on this PC: the chosen folders and where the scan of them stands. */
  localGet(): Promise<LocalLibraryDto>;
  onLocal(cb: (s: LocalLibraryDto) => void): Promise<() => void>;
  /** The songs whose title, artist or album contain `query` (all of them for an empty one), in collection order. */
  localTracks(query: string): Promise<TrackDto[]>;
  /** Asks which folder to add in the system's own dialog, then scans it. Choosing nothing changes nothing. */
  localAddFolder(): Promise<LocalLibraryDto>;
  localRemoveFolder(folder: string): Promise<LocalLibraryDto>;
  /** Android: asks for the permission to read the phone's music (the system's dialog), then reads it. */
  localAllowMusic(): Promise<LocalLibraryDto>;
  /** Android: adds songs chosen in the system's document picker. Choosing nothing changes nothing. */
  localAddFiles(): Promise<LocalLibraryDto>;
  /** Android: takes a file added with the picker out of the list (the file stays on the phone). */
  localRemoveFile(path: string): Promise<LocalLibraryDto>;
  /** Reads the chosen folders again (only the files that changed). */
  localRescan(): Promise<LocalLibraryDto>;
  /** The songs kept on this PC after they were played (they play again without the network), and the room they may take. */
  audioCacheGet(): Promise<AudioCacheDto>;
  /** 0 keeps nothing and empties the cache. */
  audioCacheSetLimit(limitMb: number): Promise<AudioCacheDto>;
  /** Removes the songs kept because they played; the songs of the lists kept offline stay. */
  audioCacheClear(): Promise<AudioCacheDto>;
  /** The lists kept offline (`liked`, `playlist:<id>`) and how far downloading their songs has got. */
  offlineGet(): Promise<OfflineDto>;
  /** Starts or stops keeping a list offline. A list let go keeps its songs until they make way like any played song. */
  offlineKeep(list: string, keep: boolean): Promise<OfflineDto>;
  onOffline(cb: (s: OfflineDto) => void): Promise<() => void>;
  /** Which of these songs (keys) have lost their file: moved, renamed, deleted, or on a drive that is not connected. */
  localMissing(keys: string[]): Promise<string[]>;
}

/** Everything the UI needs from Rust. Implemented by Tauri at runtime and by a mock in the browser and in tests. */
/** The vibrations a gesture can end with (Android). */
export type Haptic = 'tick' | 'confirm' | 'reject' | 'press';

export interface Backend extends LibraryBackend {
  getState(): Promise<PlayerStateDto>;
  dispatch(command: CommandDto): Promise<void>;
  /** Subscribes to state pushes; resolves to an unsubscribe function. */
  onState(cb: (state: PlayerStateDto) => void): Promise<() => void>;
  /** Subscribes to position-only pushes, sent instead of a full state while nothing but the position moved. */
  onPosition(cb: (p: PositionDto) => void): Promise<() => void>;
  windowInfo(): Promise<WindowInfoDto>;
  /** Output volume, 0-100. */
  setVolume(percent: number): Promise<void>;
  /** Seconds one song fades into the next, 0 (off) to 12. Songs that end by themselves fade; skips and seeks stay instant. */
  setCrossfade(seconds: number): Promise<void>;
  /** Whether automix chooses how each measured pair of songs goes into the next (gapless, beat-matched or outro mix). */
  setAutomix(on: boolean): Promise<void>;
  /** On a metered connection, fetch and measure ahead anyway (the next song, automix's measuring). */
  setFetchAheadOnMetered(on: boolean): Promise<void>;
  /** The phone's network as Android reports it (never on the desktop, which reports no metering). */
  onNetwork(cb: (n: NetworkDto) => void): Promise<() => void>;
  /** Whether songs are brought to a common loudness. What is playing follows at once. */
  setLeveling(on: boolean): Promise<void>;
  /** The loudness (LUFS) they are brought to. */
  setLevelTarget(lufs: number): Promise<void>;
  /** Whether a yt-dlp that is found may be run. Off by default. */
  setYtdlp(on: boolean): Promise<void>;
  /** Makes the native window frame and backdrop follow the chosen theme; `null` follows the system again. */
  setWindowTheme(theme: 'dark' | 'light' | null): Promise<void>;
  /** Android: whether the page takes the system's Back gesture (see systemback.svelte.ts). Not called elsewhere. */
  setBackEnabled(enabled: boolean): Promise<void>;
  /** Android: a short vibration (the system's touch-feedback setting decides whether it is felt). Not called elsewhere. */
  haptic(kind: Haptic): Promise<void>;
  /** Colours the native window's border (and the Windows title bar) like the cover-tinted theme; `null` goes back to the system's. */
  setWindowTint(tint: WindowTint | null): Promise<void>;
  /** Where the log file is, for the Diagnostics section. */
  logInfo(): Promise<LogInfoDto>;
  openLogFolder(): Promise<void>;
  /** Opens Pyxee's releases page in the default browser. */
  openReleasePage(): Promise<void>;
  /** Whether the app was started with `PYXEE_PERF=1` (the window then logs what it does; see `perf.ts`). */
  perfEnabled(): Promise<boolean>;
  /** `PYXEE_SEEK_MODE`: how the seek bar fills in (step, pixel, glide or steps; anything else is step). */
  seekMode(): Promise<string>;
  /** The system the app runs on: `windows`, `linux` or `macos`. */
  platform(): Promise<string>;
  perfLog(report: PerfReportDto): Promise<void>;
  /** Looks for a newer Pyxee release on GitHub. */
  updateCheckApp(): Promise<AppUpdateDto>;
  /** Downloads the installer, checks its SHA-256, starts it and quits Pyxee. Rejects with a readable message. */
  updateInstallApp(): Promise<void>;
  /** Compares the yt-dlp in use with the published one. */
  updateCheckYtdlp(): Promise<YtdlpUpdateDto>;
  /** Downloads, verifies and swaps in the newest yt-dlp; resolves to its version. The old one is kept if anything fails. */
  updateInstallYtdlp(): Promise<string>;
  /** Where a Pyxee or yt-dlp install is (downloading, verifying, testing, starting); only while one runs. */
  onUpdateProgress(cb: (p: UpdateProgressDto) => void): Promise<() => void>;
  /** How far the matching of an imported song list is (one event per listed song). */
  onImportProgress(cb: (p: ProgressDto) => void): Promise<() => void>;
  /** How far Refresh covers is: songs checked of all (none at the start, then one event per song). */
  onCoverProgress(cb: (p: ProgressDto) => void): Promise<() => void>;
  /** Messages for the listener that are not player state (a song was skipped, a stream was cut off). */
  onNotice(cb: (message: string) => void): Promise<() => void>;
  /** What audio a queue entry's stream carries (for example "Opus · 139 kbps"), sent when its stream has opened. */
  onQuality(cb: (q: QualityDto) => void): Promise<() => void>;
  /** How loud a queue entry's song is from start to end (for the seek line's waveform), sent once its source has been measured. */
  onShape(cb: (s: ShapeDto) => void): Promise<() => void>;
  /** Rejects with a `SearchErrorDto` (offline, rate limited, tool missing, ...). */
  search(query: string, filter: SearchFilterDto): Promise<SearchResponseDto>;
  /** Live suggestions; never rejects (no suggestions beats an error while typing). */
  suggest(prefix: string): Promise<string[]>;
  searchFilters(): Promise<FilterInfoDto[]>;
  /** Demo tracks for the simulated engine; removed once real search lands (milestone 4). */
  devCatalog(): Promise<TrackDto[]>;

  /** The bytes of a cover (YouTube or Google image hosts only), for the colour of the album art; rejects when it cannot be fetched. */
  coverBytes(url: string): Promise<ArrayBuffer>;
  /** Lyrics from LRCLIB; never rejects (a failed lookup is `{ kind: 'error' }`). */
  lyricsGet(track: TrackDto): Promise<LyricsDto>;
  sleepSet(setting: SleepSettingDto): Promise<void>;
  sleepCancel(): Promise<void>;
  /** "+15 minutes" on a running time timer (starts one if none runs). */
  sleepExtend(minutes: number): Promise<void>;
  sleepGet(): Promise<SleepStateDto>;
  onSleep(cb: (s: SleepStateDto) => void): Promise<() => void>;
  /** The tray, System settings changed outside the window (the tray menu's "Always on top"). */
  onShellSettings(cb: (s: ShellSettingsDto) => void): Promise<() => void>;
  shellGet(): Promise<ShellSettingsDto>;
  /** Saves the tray / start-with-Windows / toast settings; resolves to what is now in effect. */
  shellSet(settings: ShellSettingsDto): Promise<ShellSettingsDto>;
  /** The song behind a `yt:` key taken from a pasted link (its title, artist, length and cover). Rejects with a `SearchErrorDto`. */
  linkTrack(key: string): Promise<TrackDto>;
  /** Saves a playlist to a file chosen in the system's save dialog. Resolves to a note for the listener, or `null` when the dialog was closed. */
  playlistExport(id: number): Promise<string | null>;
  /** Asks for a playlist file in the system's dialog and makes a new playlist of it. `null` when the dialog was closed. */
  playlistImport(): Promise<ImportedPlaylistDto | null>;
  /**
   * Settings > Library: saves the whole library (likes, playlists, saved albums, history) to a file chosen in the
   * system's save dialog, suggested as `fileName`. Resolves to a note for the listener, or `null` when the dialog was closed.
   */
  libraryBackup(fileName: string): Promise<string | null>;
  /** Asks for a backup file and says what it holds; nothing changes yet. `null` when the dialog was closed. */
  libraryRestorePick(): Promise<BackupSummaryDto | null>;
  /** Lets the chosen backup go. */
  libraryRestoreCancel(): Promise<void>;
  /** Replaces the library with the chosen backup (a copy of the library as it was is kept first). */
  libraryRestoreApply(): Promise<BackupSummaryDto>;
  /** Puts back the library the last restore replaced. */
  libraryRestoreUndo(): Promise<void>;
  /** Makes a new playlist of the public YouTube, YouTube Music or Deezer playlist a pasted link names (a Deezer one is matched song by song on YouTube Music, reported like a song list's import). */
  playlistImportLink(link: string): Promise<ImportedPlaylistDto>;
  /** The video file chosen for behind Now Playing, if any (Settings > Layout). */
  backdropVideoGet(): Promise<BackdropVideoDto | null>;
  /** Asks for a video file in the system's dialog; `null` when it was closed without a choice. */
  backdropVideoPick(): Promise<BackdropVideoDto | null>;
  backdropVideoClear(): Promise<void>;
  /** The video-only streams of a song's music video, at most `maxHeight` tall, tallest first (YouTube songs only). */
  videoStreamsGet(key: string, maxHeight: number): Promise<VideoStreamDto[]>;
  /** The output devices that are connected and the one chosen (`selected`; `null` follows the system default). */
  audioDevicesGet(): Promise<AudioDevicesDto>;
  /** Chooses the output device by the id `audioDevicesGet` gave; `null` follows the system default again. Rejects an id that is not connected. */
  audioDeviceSet(id: string | null): Promise<AudioDevicesDto>;
  /** Signs out of Last.fm: forgets the saved sign-in, deletes the scrobbles still waiting and turns scrobbling off. Resolves to what is now in effect. */
  lastfmClear(): Promise<ShellSettingsDto>;
  /** Whether the listener's own Spotify app (client id) is set and signed in. */
  spotifyStatus(): Promise<SpotifyStatusDto>;
  /**
   * Saves the client id and opens Spotify's sign-in page in the browser; resolves once the browser came back (or
   * after five minutes). Rejects with a plain sentence (a client id of the wrong shape, the sign-in refused or not
   * finished in time).
   */
  spotifyConnect(clientId: string): Promise<SpotifyStatusDto>;
  /** Forgets the sign-in; the client id stays. */
  spotifyDisconnect(): Promise<SpotifyStatusDto>;
  /** The listener's Liked Songs (id `liked`) and playlists. Rejects with a plain sentence. */
  spotifyPlaylists(): Promise<SpotifyPlaylistDto[]>;
  /**
   * Makes a Pyxee playlist of a Spotify playlist: each song is looked up on YouTube Music (progress as
   * `onImportProgress`). Rejects with a plain sentence.
   */
  spotifyImport(id: string, name: string): Promise<ImportedPlaylistDto>;
  sponsorBlockGet(): Promise<SponsorBlockDto>;
  /** Sets SponsorBlock. Rejects a server address that is not plain https. Resolves to what was saved (categories cleaned up). */
  sponsorBlockSet(settings: SponsorBlockDto): Promise<SponsorBlockDto>;
  eqGet(): Promise<EqDto>;
  /** Sets the equalizer. `save` is false while a slider is being dragged: the engine follows, the file is not written. */
  eqSet(eq: EqDto, save: boolean): Promise<EqDto>;
  tuneGet(): Promise<TuneDto>;
  /** Sets tempo (thousandths of normal speed) and pitch (cents). `save` is false while a slider is being dragged: the engine follows, the file is not written. */
  tuneSet(tune: TuneDto, save: boolean): Promise<TuneDto>;
  /** Tray flyout and mini player. */
  flyoutHide(): Promise<void>;
  flyoutOpenMain(): Promise<void>;
  miniToggle(): Promise<void>;
  mainShow(): Promise<void>;
}

export function toSearchError(e: unknown): SearchErrorDto {
  if (typeof e === 'object' && e !== null && 'kind' in e && 'message' in e) return e as SearchErrorDto;
  return { kind: 'other', message: e instanceof Error ? e.message : String(e) };
}

export const STATE_EVENT = 'player-state';
export const POSITION_EVENT = 'player-position';
export const LIBRARY_EVENT = 'library-changed';
export const LOCAL_EVENT = 'local-changed';
export const NETWORK_EVENT = 'network-changed';
/** The phone's network: whether there is one and whether it is metered. */
export interface NetworkDto {
  online: boolean;
  metered: boolean;
}
export const NOTICE_EVENT = 'notice';
export const QUALITY_EVENT = 'stream-quality';
export const SHAPE_EVENT = 'song-shape';
export const UPDATE_PROGRESS_EVENT = 'update-progress';
export const IMPORT_PROGRESS_EVENT = 'import-progress';
export const COVER_PROGRESS_EVENT = 'cover-progress';
export const SLEEP_EVENT = 'sleep-state';
export const SHELL_EVENT = 'shell-settings';
export const OFFLINE_EVENT = 'offline-changed';

/** Error text from a rejected call: Rust sends plain strings; anything else gets a generic sentence. */
/**
 * True when a read failed because the thing is gone (a deleted playlist), as opposed to a failure that may pass.
 * Rust's `LibraryError::NotFound` and the mock both say "... no longer exists"; that sentence is the contract.
 */
export function isNotFound(e: unknown): boolean {
  return /\bno longer exists\b/i.test(messageOf(e));
}

export function messageOf(e: unknown): string {
  if (typeof e === 'string') return e;
  if (e instanceof Error) return e.message;
  return 'Something went wrong. Please try again.';
}

export async function tauriBackend(): Promise<Backend> {
  const { invoke } = await import('@tauri-apps/api/core');
  const { getCurrentWebviewWindow } = await import('@tauri-apps/api/webviewWindow');
  // Listen as this window, not as "any": Rust skips the windows whose page is asleep, but only for window listeners.
  const here = getCurrentWebviewWindow();
  const listen = <T>(event: string, cb: (e: { payload: T }) => void) => here.listen<T>(event, cb);
  return {
    getState: () => invoke<PlayerStateDto>('get_state'),
    dispatch: (command) => invoke<void>('dispatch', { command }),
    onState: async (cb) => listen<PlayerStateDto>(STATE_EVENT, (e) => cb(e.payload)),
    onPosition: async (cb) => listen<PositionDto>(POSITION_EVENT, (e) => cb(e.payload)),
    windowInfo: () => invoke<WindowInfoDto>('window_info'),
    setVolume: (percent) => invoke<void>('set_volume', { percent: Math.round(percent) }),
    setCrossfade: (seconds) => invoke<void>('set_crossfade', { seconds: Math.round(seconds) }),
    setAutomix: (on) => invoke<void>('set_automix', { on }),
    setFetchAheadOnMetered: (on) => invoke<void>('set_fetch_ahead_on_metered', { on }),
    onNetwork: async (cb) => listen<NetworkDto>(NETWORK_EVENT, (e) => cb(e.payload)),
    setLeveling: (on) => invoke<void>('set_leveling', { on }),
    setLevelTarget: (lufs) => invoke<void>('set_level_target', { lufs }),
    setYtdlp: (on) => invoke<void>('set_ytdlp', { on }),
    setWindowTheme: (theme) => invoke<void>('set_window_theme', { theme }).catch(() => {}),
    setBackEnabled: (enabled) => invoke<void>('set_back_enabled', { enabled }),
    haptic: (kind) => invoke<void>('haptic', { kind }),
    setWindowTint: (tint) =>
      invoke<void>('set_window_tint', {
        border: tint?.border ?? null,
        caption: tint?.caption ?? null,
        text: tint?.text ?? null,
      }).catch(() => {}),
    logInfo: () => invoke<LogInfoDto>('get_log_info'),
    openLogFolder: () => invoke<void>('open_log_folder'),
    openReleasePage: () => invoke<void>('open_release_page'),
    perfEnabled: () => invoke<boolean>('perf_enabled'),
    seekMode: () => invoke<string>('seek_mode'),
    platform: () => invoke<string>('platform'),
    perfLog: (report) => invoke<void>('perf_log', { report }),
    updateCheckApp: () => invoke<AppUpdateDto>('update_check_app'),
    updateInstallApp: () => invoke<void>('update_install_app'),
    updateCheckYtdlp: () => invoke<YtdlpUpdateDto>('update_check_ytdlp'),
    updateInstallYtdlp: () => invoke<string>('update_install_ytdlp'),
    onUpdateProgress: async (cb) => listen<UpdateProgressDto>(UPDATE_PROGRESS_EVENT, (e) => cb(e.payload)),
    onImportProgress: async (cb) => listen<ProgressDto>(IMPORT_PROGRESS_EVENT, (e) => cb(e.payload)),
    onCoverProgress: async (cb) => listen<ProgressDto>(COVER_PROGRESS_EVENT, (e) => cb(e.payload)),
    onNotice: async (cb) => listen<NoticeDto>(NOTICE_EVENT, (e) => cb(e.payload.message)),
    onQuality: async (cb) => listen<QualityDto>(QUALITY_EVENT, (e) => cb(e.payload)),
    onShape: async (cb) => listen<ShapeDto>(SHAPE_EVENT, (e) => cb(e.payload)),
    search: (query, filter) => invoke<SearchResponseDto>('search', { query, filter }),
    suggest: (prefix) => invoke<string[]>('suggest', { prefix }).catch(() => []),
    searchFilters: () => invoke<FilterInfoDto[]>('search_filters'),
    getLibrary: () => invoke<LibrarySnapshotDto>('get_library'),
    onLibrary: async (cb) => listen<LibrarySnapshotDto>(LIBRARY_EVENT, (e) => cb(e.payload)),
    setLiked: (track, liked) => invoke<void>('library_set_liked', { track, liked }),
    likedGet: () => invoke<TrackDto[]>('liked_get'),
    playlistCreate: (name, tracks) => invoke<number>('playlist_create', { name, tracks }),
    playlistRename: (id, name) => invoke<void>('playlist_rename', { id, name }),
    playlistDelete: (id) => invoke<PlaylistSnapshotDto>('playlist_delete', { id }),
    playlistRestore: (snapshot) => invoke<void>('playlist_restore', { snapshot }),
    playlistAdd: (id, tracks) => invoke<AddResultDto>('playlist_add', { id, tracks }),
    playlistGet: (id) => invoke<PlaylistDto>('playlist_get', { id }),
    playlistRemoveEntry: (entryId) => invoke<RemovedEntryDto>('playlist_remove_entry', { entryId }),
    playlistRestoreEntry: (removed) => invoke<number>('playlist_restore_entry', { removed }),
    playlistRemoveEntries: (entryIds) => invoke<RemovedEntryDto[]>('playlist_remove_entries', { entryIds }),
    playlistRestoreEntries: (removed) => invoke<number[]>('playlist_restore_entries', { removed }),
    playlistMoveEntry: (entryId, to) => invoke<void>('playlist_move_entry', { entryId, to }),
    playlistSetOrder: (id, entryIds) => invoke<number[]>('playlist_set_order', { id, entryIds }),
    historyGet: (limit) => invoke<HistoryItemDto[]>('history_get', { limit }),
    historyClear: () => invoke<HistoryItemDto[]>('history_clear'),
    libraryRefreshCovers: () => invoke<CoverRefreshDto>('library_refresh_covers'),
    libraryAlbums: () => invoke<AlbumsDto>('library_albums'),
    libraryArtists: () => invoke<ArtistsDto>('library_artists'),
    libraryAlbum: (key) => invoke<AlbumPageDto | null>('library_album', { key }),
    albumPlaylist: (title, artist, releaseId) => invoke<string | null>('album_playlist', { title, artist, releaseId }),
    historyRemove: (key) => invoke<HistoryItemDto[]>('history_remove', { key }),
    historyRestore: (items) => invoke<void>('history_restore', { items }),
    homeGet: () => invoke<HomeDto>('home_get'),
    smartListsGet: () => invoke<SmartListDto[]>('smart_lists_get'),
    reviewGet: (bounds) => invoke<ReviewDto>('review_get', { bounds }),
    releaseSave: (r) => invoke<boolean>('release_save', { id: r.id, title: r.title, artist: r.artist, subtitle: r.subtitle, thumbnail: r.thumbnail }),
    releaseForget: (id) => invoke<SavedReleaseDto | null>('release_forget', { id }),
    releaseRestore: (release) => invoke<boolean>('release_restore', { release }),
    relatedGet: (key, count) => invoke<TrackDto[]>('related_get', { key, count }),
    genresGet: () => invoke<GenreDto[]>('genres_get'),
    genreGet: (params) => invoke<ExploreShelfDto[]>('genre_get', { params }),
    playlistTracksGet: (id) => invoke<TrackDto[]>('playlist_tracks_get', { id }),
    chartsGet: (country) => invoke<ChartsDto>('charts_get', { country }),
    stationGet: (id, count) => invoke<TrackDto[]>('station_get', { id, count }),
    artistGet: (id) => invoke<ArtistDto>('artist_get', { id }),
    artistFind: (name) => invoke<string | null>('artist_find', { name }),
    localGet: () => invoke<LocalLibraryDto>('local_get'),
    onLocal: async (cb) => listen<LocalLibraryDto>(LOCAL_EVENT, (e) => cb(e.payload)),
    localTracks: (query) => invoke<TrackDto[]>('local_tracks', { query }),
    localAddFolder: () => invoke<LocalLibraryDto>('local_add_folder'),
    localRemoveFolder: (folder) => invoke<LocalLibraryDto>('local_remove_folder', { folder }),
    localAllowMusic: () => invoke<LocalLibraryDto>('local_allow_music'),
    localAddFiles: () => invoke<LocalLibraryDto>('local_add_files'),
    localRemoveFile: (path) => invoke<LocalLibraryDto>('local_remove_file', { path }),
    localRescan: () => invoke<LocalLibraryDto>('local_rescan'),
    audioCacheGet: () => invoke<AudioCacheDto>('audio_cache_get'),
    audioCacheSetLimit: (limitMb) => invoke<AudioCacheDto>('audio_cache_set_limit', { limitMb }),
    audioCacheClear: () => invoke<AudioCacheDto>('audio_cache_clear'),
    offlineGet: () => invoke<OfflineDto>('offline_get'),
    offlineKeep: (list, keep) => invoke<OfflineDto>('offline_keep', { list, keep }),
    onOffline: async (cb) => listen<OfflineDto>(OFFLINE_EVENT, (e) => cb(e.payload)),
    localMissing: (keys) => invoke<string[]>('local_missing', { keys }),
    devCatalog: () => invoke<TrackDto[]>('dev_catalog'),
    coverBytes: (url) => invoke<ArrayBuffer>('cover_bytes', { url }),
    lyricsGet: (t) =>
      invoke<LyricsDto>('lyrics_get', { key: t.key, title: t.title, artist: t.artist, durationMs: t.durationMs }).catch(
        (e): LyricsDto => ({ kind: 'error', message: messageOf(e) }),
      ),
    sleepSet: (setting) => invoke<void>('sleep_set', { setting }),
    sleepCancel: () => invoke<void>('sleep_cancel'),
    sleepExtend: (minutes) => invoke<void>('sleep_extend', { minutes }),
    sleepGet: () => invoke<SleepStateDto>('sleep_get'),
    onSleep: async (cb) => listen<SleepStateDto>(SLEEP_EVENT, (e) => cb(e.payload)),
    onShellSettings: async (cb) => listen<ShellSettingsDto>(SHELL_EVENT, (e) => cb(e.payload)),
    spotifyStatus: () => invoke<SpotifyStatusDto>('spotify_status'),
    spotifyConnect: (clientId) => invoke<SpotifyStatusDto>('spotify_connect', { clientId }),
    spotifyDisconnect: () => invoke<SpotifyStatusDto>('spotify_disconnect'),
    spotifyPlaylists: () => invoke<SpotifyPlaylistDto[]>('spotify_playlists'),
    spotifyImport: (id, name) => invoke<ImportedPlaylistDto>('spotify_import', { id, name }),
    sponsorBlockGet: () => invoke<SponsorBlockDto>('sponsorblock_get'),
    sponsorBlockSet: (settings) => invoke<SponsorBlockDto>('sponsorblock_set', { settings }),
    eqGet: () => invoke<EqDto>('eq_get'),
    eqSet: (eq, save) => invoke<EqDto>('eq_set', { eq, save }),
    tuneGet: () => invoke<TuneDto>('tune_get'),
    tuneSet: (tune, save) => invoke<TuneDto>('tune_set', { tune, save }),
    shellGet: () => invoke<ShellSettingsDto>('shell_get'),
    shellSet: (settings) => invoke<ShellSettingsDto>('shell_set', { settings }),
    lastfmClear: () => invoke<ShellSettingsDto>('lastfm_clear'),
    linkTrack: (key) => invoke<TrackDto>('link_track', { key }),
    playlistExport: (id) => invoke<string | null>('playlist_export', { id }),
    libraryBackup: (fileName) => invoke<string | null>('library_backup', { fileName }),
    libraryRestorePick: () => invoke<BackupSummaryDto | null>('library_restore_pick'),
    libraryRestoreCancel: () => invoke<void>('library_restore_cancel'),
    libraryRestoreApply: () => invoke<BackupSummaryDto>('library_restore_apply'),
    libraryRestoreUndo: () => invoke<void>('library_restore_undo'),
    playlistImport: () => invoke<ImportedPlaylistDto | null>('playlist_import'),
    playlistImportLink: (link) => invoke<ImportedPlaylistDto>('playlist_import_link', { link }),
    backdropVideoGet: () => invoke<BackdropVideoDto | null>('backdrop_video_get'),
    backdropVideoPick: () => invoke<BackdropVideoDto | null>('backdrop_video_pick'),
    backdropVideoClear: () => invoke<void>('backdrop_video_clear'),
    videoStreamsGet: (key, maxHeight) => invoke<VideoStreamDto[]>('video_streams_get', { key, maxHeight }),
    audioDevicesGet: () => invoke<AudioDevicesDto>('audio_devices_get'),
    audioDeviceSet: (id) => invoke<AudioDevicesDto>('audio_device_set', { id }),
    flyoutHide: () => invoke<void>('flyout_hide'),
    flyoutOpenMain: () => invoke<void>('flyout_open_main'),
    miniToggle: () => invoke<void>('mini_toggle'),
    mainShow: () => invoke<void>('main_show'),
  };
}

export async function createBackend(): Promise<Backend> {
  if (typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window) return tauriBackend();
  // Outside the app window (a browser) there is only the mock backend, which is a developer tool: a production build has
  // no copy of it (the bundler drops this block), and says so.
  if (__DEV_TOOLS__) {
    const { MockBackend } = await import('./mock');
    const mock = new MockBackend();
    mock.start(1000); // like the app: the position is reported once per second of the song
    return mock;
  }
  throw new Error('Pyxee has to run in its own window; it cannot start in a browser.');
}
