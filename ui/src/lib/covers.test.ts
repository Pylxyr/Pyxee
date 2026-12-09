import { describe, expect, it } from 'vitest';
import { coverRefreshMessage } from './covers';

describe('coverRefreshMessage', () => {
  it('says what changed, what was already right, and why it stopped', () => {
    expect(coverRefreshMessage({ checked: 0, updated: 0, stopped: null })).toBe('No saved YouTube songs to refresh.');
    expect(coverRefreshMessage({ checked: 1, updated: 0, stopped: null })).toBe('Checked 1 song: every cover was already right.');
    expect(coverRefreshMessage({ checked: 140, updated: 12, stopped: null })).toBe('New covers for 12 songs (140 checked).');
    expect(coverRefreshMessage({ checked: 40, updated: 1, stopped: 'YouTube is rate-limiting' })).toBe(
      'New covers for 1 song (40 checked). Stopped early (YouTube is rate-limiting): run it again later to do the rest.',
    );
  });
});
