import { persist } from './persist';
import { DEFAULT_ANCHOR, isAnchor, type Anchor } from './island';
import { isUiScale, type UiScale } from './uiscale';

const KEY = 'pyxee.volume';
const SCALE_KEY = 'pyxee.uiScale';
const FADE_KEY = 'pyxee.crossfade';
const AUTOMIX_KEY = 'pyxee.automix';
const FETCH_AHEAD_KEY = 'pyxee.fetchAheadOnMetered';
const HIDE_UPCOMING_KEY = 'pyxee.hideUpcoming';
const VIDEO_BACKDROP_KEY = 'pyxee.videoBackdrop';
const VIDEO_HEIGHT_KEY = 'pyxee.videoMaxHeight';
const LEVELING_KEY = 'pyxee.leveling';
const LEVEL_TARGET_KEY = 'pyxee.levelTarget';
const YTDLP_KEY = 'pyxee.useYtdlp';
const UPDATE_START_KEY = 'pyxee.checkUpdatesAtStart';
const SIDE_KEY = 'pyxee.sideCollapsed';
const ISLAND_KEY = 'pyxee.islandAnchor';

function loadIsland(): Anchor {
  try {
    const v = localStorage.getItem(ISLAND_KEY);
    return isAnchor(v) ? v : DEFAULT_ANCHOR;
  } catch {
    return DEFAULT_ANCHOR;
  }
}

/** The crossfade lengths offered (seconds), 0 being off. The audio engine accepts 0 to 12. */
export const CROSSFADE_SECONDS = [0, 2, 3, 4, 5, 6, 8, 10, 12] as const;

function loadFade(): number {
  try {
    const v = Number(localStorage.getItem(FADE_KEY));
    return (CROSSFADE_SECONDS as readonly number[]).includes(v) && localStorage.getItem(FADE_KEY) !== null ? v : 0;
  } catch {
    return 0;
  }
}

/** The loudness targets offered (LUFS), loudest first. -23 is the EBU R128 level for broadcast. */
export const LEVEL_TARGETS = [
  { lufs: -11, label: 'Loud (-11 LUFS)' },
  { lufs: -14, label: 'Normal (-14 LUFS)' },
  { lufs: -19, label: 'Quiet (-19 LUFS)' },
  { lufs: -23, label: 'Broadcast (-23 LUFS, EBU R128)' },
] as const;
const DEFAULT_LEVEL_TARGET = -14;

function loadLevelTarget(): number {
  try {
    const v = Number(localStorage.getItem(LEVEL_TARGET_KEY));
    return LEVEL_TARGETS.some((t) => t.lufs === v) ? v : DEFAULT_LEVEL_TARGET;
  } catch {
    return DEFAULT_LEVEL_TARGET;
  }
}

/** Whether automix chooses how songs go into each other. Off unless the person turned it on. */
function loadAutomix(): boolean {
  try {
    return localStorage.getItem(AUTOMIX_KEY) === 'true';
  } catch {
    return false;
  }
}

/** Whether the next song, automix's measuring and the music video behind Now Playing are fetched on mobile data too. Off by default. */
function loadFetchAhead(): boolean {
  try {
    return localStorage.getItem(FETCH_AHEAD_KEY) === 'true';
  } catch {
    return false;
  }
}

/** What plays behind Now Playing: nothing, a video file of yours, or the song's music video. Off unless the person chose. */
export type VideoBackdropMode = 'off' | 'file' | 'youtube';
function loadVideoBackdrop(): VideoBackdropMode {
  try {
    const v = localStorage.getItem(VIDEO_BACKDROP_KEY);
    return v === 'file' || v === 'youtube' ? v : 'off';
  } catch {
    return 'off';
  }
}

/** The tallest music video asked for, in pixels: 4K at most. */
export const VIDEO_HEIGHTS = [720, 1080, 1440, 2160] as const;
export type VideoHeight = (typeof VIDEO_HEIGHTS)[number];
function loadVideoHeight(): VideoHeight {
  try {
    const v = Number(localStorage.getItem(VIDEO_HEIGHT_KEY));
    return (VIDEO_HEIGHTS as readonly number[]).includes(v) ? (v as VideoHeight) : 1080;
  } catch {
    return 1080;
  }
}

/** Whether the Queue veils the songs still to come. Off unless the person turned it on. */
function loadHideUpcoming(): boolean {
  try {
    return localStorage.getItem(HIDE_UPCOMING_KEY) === 'true';
  } catch {
    return false;
  }
}

/** Whether songs are brought to a common level. On unless the person turned it off. */
function loadLeveling(): boolean {
  try {
    return localStorage.getItem(LEVELING_KEY) !== 'false';
  } catch {
    return true;
  }
}

/** Whether a yt-dlp that Pyxee finds may be used. Off unless the person turned it on, so an old copy is never started by itself. */
function loadYtdlp(): boolean {
  try {
    return localStorage.getItem(YTDLP_KEY) === 'true';
  } catch {
    return false;
  }
}

/** Whether the sidebar of a wide window is folded to its icons. Open unless the person folded it. */
/** How Library's Artists are ordered. */
export type ArtistSort = 'songs' | 'name' | 'added';
const ARTIST_SORT_KEY = 'pyxee.artistSort';
function loadArtistSort(): ArtistSort {
  try {
    const v = localStorage.getItem(ARTIST_SORT_KEY);
    return v === 'name' || v === 'added' ? v : 'songs';
  } catch {
    return 'songs';
  }
}

/** How Library's Albums are ordered. */
export type AlbumSort = 'added' | 'title' | 'artist' | 'year';
const ALBUM_SORT_KEY = 'pyxee.albumSort';
function loadAlbumSort(): AlbumSort {
  try {
    const v = localStorage.getItem(ALBUM_SORT_KEY);
    return v === 'title' || v === 'artist' || v === 'year' ? v : 'added';
  } catch {
    return 'added';
  }
}

function loadSideCollapsed(): boolean {
  try {
    return localStorage.getItem(SIDE_KEY) === 'true';
  } catch {
    return false;
  }
}

/** Whether Pyxee looks for a newer version of itself when it starts. Off unless the person turned it on. */
function loadCheckAtStart(): boolean {
  try {
    return localStorage.getItem(UPDATE_START_KEY) === 'true';
  } catch {
    return false;
  }
}

function loadScale(): UiScale {
  try {
    const v = localStorage.getItem(SCALE_KEY);
    return isUiScale(v) ? v : 'auto';
  } catch {
    return 'auto';
  }
}

function load(): number {
  try {
    const v = Number(localStorage.getItem(KEY));
    return Number.isFinite(v) && v >= 0 && v <= 100 && localStorage.getItem(KEY) !== null ? v : 80;
  } catch {
    return 80;
  }
}

/** Volume (0-100). Stored in the UI for now; the audio engine consumes it once real playback lands (milestone 4). */
class Prefs {
  volume = $state(load());
  /** How many seconds one song fades into the next (0 = off, songs join without a gap). Pushed to the audio engine like the volume. */
  crossfade = $state(loadFade());
  setCrossfade(seconds: number) {
    const nearest = [...CROSSFADE_SECONDS].reduce((best, s) => (Math.abs(s - seconds) < Math.abs(best - seconds) ? s : best), 0);
    this.crossfade = Number.isFinite(seconds) ? nearest : 0;
    try {
      localStorage.setItem(FADE_KEY, String(this.crossfade));
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** Let automix choose, for each pair of songs, a gapless join, a beat-matched mix or an outro mix (Settings -> Playback). */
  automix = $state(loadAutomix());
  setAutomix(on: boolean) {
    this.automix = on;
    try {
      localStorage.setItem(AUTOMIX_KEY, String(on));
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /**
   * On a metered connection (mobile data, a hotspot), still download the next song ahead, measure songs for automix and
   * fetch the music video behind Now Playing (Settings > Phone). Off by default; an unmetered connection is not affected.
   */
  fetchAheadOnMetered = $state(loadFetchAhead());
  setFetchAheadOnMetered(on: boolean) {
    this.fetchAheadOnMetered = on;
    try {
      localStorage.setItem(FETCH_AHEAD_KEY, String(on));
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** The video behind Now Playing (Settings > Layout). */
  videoBackdrop = $state<VideoBackdropMode>(loadVideoBackdrop());
  setVideoBackdrop(mode: VideoBackdropMode) {
    this.videoBackdrop = mode;
    try {
      localStorage.setItem(VIDEO_BACKDROP_KEY, mode);
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** How tall a music video behind Now Playing may be. */
  videoMaxHeight = $state<VideoHeight>(loadVideoHeight());
  setVideoMaxHeight(h: VideoHeight) {
    this.videoMaxHeight = h;
    try {
      localStorage.setItem(VIDEO_HEIGHT_KEY, String(h));
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** Veil the songs still to come in the Queue, so a radio or a shuffle stays a surprise (the Queue's own button). */
  hideUpcoming = $state(loadHideUpcoming());
  setHideUpcoming(on: boolean) {
    this.hideUpcoming = on;
    try {
      localStorage.setItem(HIDE_UPCOMING_KEY, String(on));
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** Bring songs to a common level (Settings -> Playback). Pushed to the audio engine, which applies it at once. */
  leveling = $state(loadLeveling());
  setLeveling(on: boolean) {
    this.leveling = on;
    try {
      localStorage.setItem(LEVELING_KEY, String(on));
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** The loudness songs are brought to while `leveling` is on (LUFS). */
  levelTarget = $state(loadLevelTarget());
  setLevelTarget(lufs: number) {
    this.levelTarget = LEVEL_TARGETS.some((t) => t.lufs === lufs) ? lufs : DEFAULT_LEVEL_TARGET;
    try {
      localStorage.setItem(LEVEL_TARGET_KEY, String(this.levelTarget));
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** Let Pyxee run a yt-dlp it finds (Settings -> Updates). Off by default; pushed to the app, which reads it before every run. */
  ytdlp = $state(loadYtdlp());
  setYtdlp(on: boolean) {
    this.ytdlp = on;
    try {
      localStorage.setItem(YTDLP_KEY, String(on));
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** Look for a newer Pyxee once when it starts (Settings -> Updates). Off by default: nothing is sent to GitHub until asked. */
  checkUpdatesAtStart = $state(loadCheckAtStart());
  setCheckUpdatesAtStart(on: boolean) {
    this.checkUpdatesAtStart = on;
    try {
      localStorage.setItem(UPDATE_START_KEY, String(on));
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** The sidebar of a wide window is folded to its icons (the toggle at its top). */
  sideCollapsed = $state(loadSideCollapsed());
  setSideCollapsed(on: boolean) {
    this.sideCollapsed = on;
    try {
      localStorage.setItem(SIDE_KEY, String(on));
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** How Library's Artists are ordered (its sort menu). */
  artistSort = $state<ArtistSort>(loadArtistSort());
  setArtistSort(v: ArtistSort) {
    this.artistSort = v;
    try {
      localStorage.setItem(ARTIST_SORT_KEY, v);
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** How Library's Albums are ordered (its sort menu). */
  albumSort = $state<AlbumSort>(loadAlbumSort());
  setAlbumSort(v: AlbumSort) {
    this.albumSort = v;
    try {
      localStorage.setItem(ALBUM_SORT_KEY, v);
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** Where the navigation island of a narrow window was left (dragged, or moved with its arrow keys). */
  islandAnchor = $state<Anchor>(loadIsland());
  setIslandAnchor(a: Anchor) {
    this.islandAnchor = a;
    try {
      localStorage.setItem(ISLAND_KEY, a);
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  /** How big the interface is drawn (Settings -> Appearance). Applied by the app shell; only the real window can zoom. */
  uiScale = $state<UiScale>(loadScale());
  setUiScale(v: UiScale) {
    this.uiScale = v;
    try {
      localStorage.setItem(SCALE_KEY, v);
      persist.touch();
    } catch {
      /* ignore */
    }
  }
  setVolume(v: number) {
    this.volume = Math.max(0, Math.min(100, Math.round(v)));
    try {
      localStorage.setItem(KEY, String(this.volume));
      persist.touch();
    } catch {
      /* ignore */
    }
  }
}

export const prefs = new Prefs();
