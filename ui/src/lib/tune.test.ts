import { describe, expect, it } from 'vitest';
import {
  PITCH_LIMIT,
  TEMPO_MAX,
  TEMPO_MIN,
  clampPitch,
  clampTempo,
  formatPitch,
  formatTempo,
  isNormal,
  pitchName,
  sliderToTempo,
  tempoName,
  tempoToSlider,
} from './tune';

describe('tempo and pitch helpers', () => {
  it('keeps values inside the limits and survives nonsense', () => {
    expect(clampTempo(0)).toBe(TEMPO_MIN);
    expect(clampTempo(99_999)).toBe(TEMPO_MAX);
    expect(clampTempo(Number.NaN)).toBe(1000);
    expect(clampTempo(1250.4)).toBe(1250);
    expect(clampPitch(-99_999)).toBe(-PITCH_LIMIT);
    expect(clampPitch(Number.POSITIVE_INFINITY)).toBe(0);
  });
  it('maps the logarithmic slider both ways, symmetrically', () => {
    expect(tempoToSlider(500)).toBeCloseTo(-1, 10);
    expect(tempoToSlider(1000)).toBe(0);
    expect(tempoToSlider(2000)).toBeCloseTo(1, 10);
    expect(sliderToTempo(-1)).toBe(500);
    expect(sliderToTempo(1)).toBe(2000);
    expect(sliderToTempo(0.3219)).toBeGreaterThan(1240);
    expect(sliderToTempo(0.3219)).toBeLessThan(1260);
    // Slightly off the middle is the middle: normal can be found by feel.
    expect(sliderToTempo(0.005)).toBe(1000);
    expect(sliderToTempo(-0.01)).toBe(1000);
    expect(sliderToTempo(0.02)).not.toBe(1000);
    expect(sliderToTempo(Number.NaN)).toBe(1000);
    for (const t of [500, 640, 800, 1000, 1100, 1250, 1500, 2000]) expect(sliderToTempo(tempoToSlider(t))).toBe(t);
  });
  it('writes tempo and pitch the way a person says them', () => {
    expect(formatTempo(1000)).toBe('1×');
    expect(formatTempo(1250)).toBe('1.25×');
    expect(formatTempo(750)).toBe('0.75×');
    expect(formatTempo(500)).toBe('0.5×');
    expect(tempoName(1500)).toBe('1.5 times normal speed');
    expect(formatPitch(0)).toBe('0');
    expect(formatPitch(200)).toBe('+2');
    expect(formatPitch(-150)).toBe('−1.5');
    expect(formatPitch(10)).toBe('+0.1');
    expect(pitchName(0)).toBe('normal pitch');
    expect(pitchName(100)).toBe('1 semitone higher');
    expect(pitchName(-250)).toBe('2.5 semitones lower');
  });
  it('knows what normal is', () => {
    expect(isNormal({ tempo: 1000, pitch: 0 })).toBe(true);
    expect(isNormal({ tempo: 1001, pitch: 0 })).toBe(false);
    expect(isNormal({ tempo: 1000, pitch: -10 })).toBe(false);
  });
});
