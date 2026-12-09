import type { CoverRefreshDto } from './bindings/CoverRefreshDto';

const songs = (n: number) => `${n} ${n === 1 ? 'song' : 'songs'}`;

/** What Library says when Refresh covers has finished. */
export function coverRefreshMessage(r: CoverRefreshDto): string {
  if (r.checked === 0) return 'No saved YouTube songs to refresh.';
  const done =
    r.updated === 0
      ? `Checked ${songs(r.checked)}: every cover was already right.`
      : `New covers for ${songs(r.updated)} (${r.checked} checked).`;
  return r.stopped ? `${done} Stopped early (${r.stopped}): run it again later to do the rest.` : done;
}
