import { describe, expect, it } from 'vitest';
import { settingMatches } from './settingsfind';

describe('Find a setting', () => {
  it('finds a category by its name, its blurb or the words for what it holds, ignoring case and accents', () => {
    expect(settingMatches('playback', 'Playback', 'Output device, crossfade', 'Crossfade')).toBe(true);
    expect(settingMatches('connections', 'Connections', 'Discord, Last.fm', 'scrobble')).toBe(true);
    expect(settingMatches('appearance', 'Appearance', 'Theme, colors and size', 'COLOUR')).toBe(true);
    expect(settingMatches('playback', 'Playback', '', 'égaliseur')).toBe(false);
    expect(settingMatches('playback', 'Playback', '', 'equaliser')).toBe(true);
  });

  it('needs every word, and an empty or one-letter query matches all', () => {
    expect(settingMatches('system', 'Windows', 'Tray', 'tray sleep')).toBe(true);
    expect(settingMatches('system', 'Windows', 'Tray', 'tray discord')).toBe(false);
    expect(settingMatches('updates', 'Updates', '', '')).toBe(true);
    expect(settingMatches('updates', 'Updates', '', 'x')).toBe(true);
  });
});
