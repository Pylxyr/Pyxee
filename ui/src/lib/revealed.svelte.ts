import { SvelteSet } from 'svelte/reactivity';
import { prefs } from './prefs.svelte';

/** Queue entries whose spoiler veil was pressed away this session (entry ids are unique for the session). */
export const revealed = new SvelteSet<number>();

/**
 * "Hide what's next" (Queue): a song still to come (`upcoming`) stays under its spoiler veil until it is pressed. The
 * Queue, the Up next lane and Now Playing's Up next all ask here, so revealing one shows it in all of them.
 */
export function veilOf(id: number, upcoming: boolean, place: number): { seed: string; detail: string; onreveal: () => void } | undefined {
  if (!prefs.hideUpcoming || !upcoming || revealed.has(id)) return undefined;
  return { seed: `veil:${id}`, detail: `, song ${place}: press to reveal it`, onreveal: () => revealed.add(id) };
}
