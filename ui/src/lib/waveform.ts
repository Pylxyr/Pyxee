/**
 * The seek line's waveform: the song's loudness shape (see `ShapeDto`: 0 to 255 per equal stretch of the song) drawn as
 * mirrored bars. It is one static picture, an SVG used as a CSS mask over the played and unplayed colours, so playing
 * moves nothing but the colour edge (which the seek bar already moves) and no frame is drawn for the picture itself.
 */

/** Fewer stretches than this is no shape worth drawing (a failed or empty measurement). */
export const MIN_BINS = 8;
/** Height in the drawing's units (the picture is stretched to the bar, so only the ratios matter). */
const H = 32;
/** The quietest stretch still shows a stub this tall, so a song's silence reads as a line and not as a gap. */
const FLOOR = 2.5;
/** Width of one bar out of its stretch's width of 1; the rest is the gap. */
const BAR = 0.64;

/** The height of a bar in the drawing for a level of 0 to 255: loudness is measured in dB, so equal steps are equal steps to the ear. */
export function barHeight(level: number): number {
  const t = Math.min(1, Math.max(0, level / 255));
  return FLOOR + (H - FLOOR) * t;
}

/** The mask's SVG source for a shape, or null when there is nothing to draw (too few stretches, or a silent song). */
export function waveSvg(bins: readonly number[] | null | undefined): string | null {
  if (!bins || bins.length < MIN_BINS || !bins.some((b) => b > 0)) return null;
  let d = '';
  bins.forEach((level, i) => {
    const h = barHeight(level);
    d += `M${+(i + (1 - BAR) / 2).toFixed(2)} ${+((H - h) / 2).toFixed(2)}h${BAR}v${+h.toFixed(2)}h-${BAR}z`;
  });
  return `<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 ${bins.length} ${H}' preserveAspectRatio='none'><path d='${d}'/></svg>`;
}

/** The same picture as a CSS `url()` for `mask-image` / the `--wave` property, or null. */
export function waveMask(bins: readonly number[] | null | undefined): string | null {
  const svg = waveSvg(bins);
  return svg ? `url("data:image/svg+xml,${svg.replace(/</g, '%3C').replace(/>/g, '%3E').replace(/#/g, '%23')}")` : null;
}
