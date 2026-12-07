import { toSearchError } from './backend';
import type { TrackDto } from './bindings/TrackDto';
import { isLocalKey } from './keys';
import { library } from './library.svelte';
import { player } from './player.svelte';
import { snackbar } from './snackbar.svelte';

/** How many similar songs are queued behind the one that was picked. */
export const RADIO_SIZE = 15;

// Only the latest pick may add to the queue: picking something else while the similar songs are still being found
// leaves the queue to the new pick.
let latest = 0;

/**
 * What a click on one song in a list does (Home, Explore): the song plays and similar songs follow it, so the rest of the
 * list the song was in is not queued. A file on this PC has no radio, so there the list is played from that file.
 * The buttons that say "Play all" or "Play recent" still play the whole list.
 */
export async function playPick(list: TrackDto[], index: number): Promise<void> {
  const picked = list[index];
  if (!picked) return;
  if (isLocalKey(picked.key)) await player.playTracks(list, index);
  else await playWithRelated(picked);
}

/**
 * Plays `seed` at once and queues songs similar to it behind it ("a radio"), so one pick keeps playing by itself.
 * The song starts without waiting for the lookup; if the lookup fails the song plays on its own and a note says so.
 */
export async function playWithRelated(seed: TrackDto): Promise<void> {
  const mine = ++latest;
  await player.playTracks([seed], 0);
  const backend = library.backend;
  if (!backend) return;
  let found: TrackDto[];
  try {
    found = await backend.relatedGet(seed.key, RADIO_SIZE);
  } catch {
    if (mine === latest) snackbar.push("Playing just this song: similar songs aren't available right now");
    return;
  }
  const seen = new Set<string>([seed.key]);
  for (const track of found) {
    if (seen.has(track.key)) continue;
    seen.add(track.key);
    // Stop if another pick came in, or the person moved on to a different song, while these were being found.
    const shown = player.shown?.track.key;
    if (mine !== latest || (shown !== undefined && shown !== seed.key)) return;
    await player.addToQueue(track);
  }
}

/** How many songs of a YouTube Music station are queued at once (the most the app asks for). */
export const STATION_SIZE = 50;

/**
 * Plays a YouTube Music station: an artist's Mix, or the radio of a release or a chart playlist (`id` as the backend
 * takes it). Its songs are fetched first (one request), then played from the top. When the station cannot be had and
 * there is a `fallback` song, that song plays with similar songs behind it instead; without one a note says why.
 * Resolves to true when the station itself plays.
 */
export async function playStation(id: string, label: string, fallback?: TrackDto): Promise<boolean> {
  const backend = library.backend;
  if (!backend) return false;
  const mine = ++latest;
  let tracks: TrackDto[];
  let why: string;
  try {
    tracks = await backend.stationGet(id, STATION_SIZE);
    why = `${label} has nothing to play right now`;
  } catch (e) {
    tracks = [];
    why = `${label} couldn't start. ${toSearchError(e).message}`.trim();
  }
  if (mine !== latest) return false;
  if (tracks.length > 0) {
    await player.playTracks(tracks, 0);
    return true;
  }
  if (fallback) await playWithRelated(fallback);
  else snackbar.push(why);
  return false;
}
