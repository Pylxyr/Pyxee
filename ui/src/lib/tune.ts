import type { TuneDto } from './bindings/TuneDto';

/** Tempo is in thousandths of normal speed, pitch in cents. The Rust side has the same limits (`pyxee_audio::tune`). */
export const TEMPO_MIN = 500;
export const TEMPO_MAX = 2000;
export const TEMPO_NORMAL = 1000;
export const PITCH_LIMIT = 1200;
export const PITCH_STEP = 10;

export const NORMAL_TUNE: TuneDto = { tempo: TEMPO_NORMAL, pitch: 0 };

/** Speeds offered as one-tap choices: most of what is wanted (a slower pass to learn a part, a quicker one for a run). */
export const TEMPO_PRESETS: readonly number[] = [750, 900, 1000, 1100, 1250, 1500];

export function clampTempo(tempo: number): number {
  if (!Number.isFinite(tempo)) return TEMPO_NORMAL;
  return Math.max(TEMPO_MIN, Math.min(TEMPO_MAX, Math.round(tempo)));
}

export function clampPitch(cents: number): number {
  if (!Number.isFinite(cents)) return 0;
  return Math.max(-PITCH_LIMIT, Math.min(PITCH_LIMIT, Math.round(cents)));
}

/**
 * The tempo slider runs on a logarithmic scale, -1 to +1 for half speed to double: the same distance either way from
 * normal, and a step is the same share of the speed everywhere (a straight line would put 0.5x to 1x in a third of the
 * track and 1x to 2x in the rest).
 */
export const TEMPO_SLIDER_STEP = 0.005;

export function tempoToSlider(tempo: number): number {
  return Math.log2(clampTempo(tempo) / TEMPO_NORMAL);
}

/** The slider position as a tempo; close to the middle is exactly normal, so it can be found again by feel. */
export function sliderToTempo(x: number): number {
  if (!Number.isFinite(x) || Math.abs(x) < 0.012) return TEMPO_NORMAL;
  return clampTempo(TEMPO_NORMAL * 2 ** x);
}

/** "1.25×", "0.5×", "1×": what the tempo is, short enough to sit by a slider. */
export function formatTempo(tempo: number): string {
  const x = clampTempo(tempo) / TEMPO_NORMAL;
  return `${Number.parseFloat(x.toFixed(2))}×`;
}

/** What a screen reader says for a tempo. */
export function tempoName(tempo: number): string {
  const x = clampTempo(tempo) / TEMPO_NORMAL;
  return `${Number.parseFloat(x.toFixed(2))} times normal speed`;
}

/** "+2", "−1.5", "0": semitones, with a real minus sign. */
export function formatPitch(cents: number): string {
  const st = clampPitch(cents) / 100;
  if (st === 0) return '0';
  const text = Number.isInteger(st) ? `${Math.abs(st)}` : Math.abs(st).toFixed(1).replace(/\.0$/, '');
  return `${st > 0 ? '+' : '−'}${text}`;
}

/** What a screen reader says for a pitch. */
export function pitchName(cents: number): string {
  const st = clampPitch(cents) / 100;
  if (st === 0) return 'normal pitch';
  const text = Number.isInteger(st) ? `${Math.abs(st)}` : Math.abs(st).toFixed(1);
  const unit = Math.abs(st) === 1 ? 'semitone' : 'semitones';
  return `${text} ${unit} ${st > 0 ? 'higher' : 'lower'}`;
}

export function isNormal(t: TuneDto): boolean {
  return t.tempo === TEMPO_NORMAL && t.pitch === 0;
}
