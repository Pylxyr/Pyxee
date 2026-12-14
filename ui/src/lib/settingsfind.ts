import type { SettingsTab } from './nav.svelte';
import { highlight } from './highlight';

/**
 * Words for "Find a setting": what each category holds, beyond its name and one-line blurb (the settings' own labels
 * and the words people use for them).
 */
const WORDS: Record<SettingsTab, string> = {
  appearance: 'theme dark light colour color accent album art cover interface size scale zoom font custom palette background image wallpaper photo visibility',
  layout: 'corners round surfaces flat panels home page top card hero blur aurora gradient vinyl wash queue panel',
  playback:
    'output device speakers headphones crossfade automix fade volume even out loudness normalise normalize target equalizer equaliser eq bass treble sponsorblock skip sponsor intro',
  system: 'tray close window always on top pin above float notification notifications media buttons previous next mini controls sleep timer stop',
  connections: 'discord rich presence last.fm lastfm scrobble spotify import playlists account',
  library: 'backup back up restore save export import move transfer copy new computer phone likes playlists history file',
  updates: 'update updates version yt-dlp ytdlp tools install download',
  diagnostics: 'log logs file folder debug problem error bug',
};

/**
 * Whether every word of `query` (two letters or more, ignoring case and accents) is found in what the category holds;
 */
export function settingMatches(id: SettingsTab, label: string, blurb: string, query: string): boolean {
  const text = `${label} ${blurb} ${WORDS[id]}`;
  const words = query.split(/[\s,]+/).filter((w) => w.trim().length >= 2);
  if (words.length === 0) return true;
  return words.every((w) => highlight(text, w).some((p) => p.hit));
}
