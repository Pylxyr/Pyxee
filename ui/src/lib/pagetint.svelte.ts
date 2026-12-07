import { heroTones } from './color';
import { coverColorsOf } from './covercolors.svelte';

/**
 * Tints the top of the page with a colour taken from a picture (Home: the song in the top card; an artist: their
 * picture). It is a custom property on the root that the page's background reads; it goes when the page does. Call it
 * while a component is being set up.
 */
export function usePageTint(url: () => string | null): void {
  const colors = coverColorsOf(url);
  $effect(() => {
    const tone = colors.value ? heroTones(colors.value).a : null;
    const root = document.documentElement;
    if (tone) root.style.setProperty('--page-tint', tone);
    else root.style.removeProperty('--page-tint');
    return () => root.style.removeProperty('--page-tint');
  });
}
