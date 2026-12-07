/**
 * The Queue as a timeline: when each song still to come will start, as an offset from now. `upcoming` is in play order
 * (shuffle included); `remainingMs` is what is left of the song playing now (0 with nothing playing). Past a song whose
 * length is unknown nothing can be said, so the rest are `null`.
 */
export function startOffsets(upcoming: { id: number; track: { durationMs: number | null } }[], remainingMs: number | null): Map<number, number | null> {
  const out = new Map<number, number | null>();
  let at: number | null = remainingMs === null ? null : Math.max(0, remainingMs);
  for (const e of upcoming) {
    out.set(e.id, at);
    const d = e.track.durationMs;
    at = at === null || d === null || !Number.isFinite(d) || d <= 0 ? null : at + d;
  }
  return out;
}

/** When the last of `upcoming` ends, as an offset from now, or `null` when a length on the way is unknown. */
export function endOffset(upcoming: { id: number; track: { durationMs: number | null } }[], remainingMs: number | null): number | null {
  const last = upcoming.at(-1);
  if (!last) return remainingMs === null ? null : Math.max(0, remainingMs);
  const start = startOffsets(upcoming, remainingMs).get(last.id) ?? null;
  const d = last.track.durationMs;
  return start === null || d === null || d <= 0 ? null : start + d;
}
