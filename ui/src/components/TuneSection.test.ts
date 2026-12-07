import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/svelte';
import TuneSection from './TuneSection.svelte';
import { tune } from '$lib/tune.svelte';
import { NORMAL_TUNE } from '$lib/tune';
import { MockBackend } from '$lib/mock';

let mock: MockBackend;

beforeEach(async () => {
  mock = new MockBackend();
  tune.settings = { ...NORMAL_TUNE };
  await tune.init(mock);
});

const slider = (name: string) => screen.getByRole('slider', { name }) as HTMLInputElement;

describe('TuneSection', () => {
  it('starts at normal speed and pitch, with nothing to reset', () => {
    render(TuneSection);
    expect(slider('Speed').value).toBe('0');
    expect(slider('Speed').getAttribute('aria-valuetext')).toBe('1 times normal speed');
    expect(slider('Pitch').value).toBe('0');
    expect(slider('Pitch').getAttribute('aria-valuetext')).toBe('normal pitch');
    expect(screen.queryByRole('button', { name: 'Back to normal' })).toBeNull();
    expect(within(screen.getByRole('group', { name: 'Tempo' })).getByRole('button', { name: '1×' }).getAttribute('aria-pressed')).toBe('true');
  });
  it('sets a speed with one tap and saves it', async () => {
    render(TuneSection);
    await fireEvent.click(within(screen.getByRole('group', { name: 'Tempo' })).getByRole('button', { name: '1.25×' }));
    expect(mock.tune.tempo).toBe(1250);
    expect(mock.tuneCalls.at(-1)!.save).toBe(true);
    expect(slider('Speed').getAttribute('aria-valuetext')).toBe('1.25 times normal speed');
    expect(screen.getByRole('button', { name: 'Back to normal' })).toBeTruthy();
  });
  it('sends every step of a drag to the engine but saves only when the slider is let go', async () => {
    render(TuneSection);
    const s = slider('Speed');
    await fireEvent.input(s, { target: { value: '0.2' } });
    await fireEvent.input(s, { target: { value: '0.3' } });
    expect(mock.tuneCalls.map((c) => c.save)).toEqual([false, false]);
    expect(mock.tune.tempo).toBeGreaterThan(1200);
    await fireEvent.change(s, { target: { value: '0.3' } });
    expect(mock.tuneCalls.at(-1)!.save).toBe(true);
  });
  it('moves the pitch in tenths of a semitone and says it in words', async () => {
    render(TuneSection);
    await fireEvent.input(slider('Pitch'), { target: { value: '-250' } });
    expect(mock.tune.pitch).toBe(-250);
    expect(mock.tune.tempo).toBe(1000);
    expect(slider('Pitch').getAttribute('aria-valuetext')).toBe('2.5 semitones lower');
    await fireEvent.change(slider('Pitch'), { target: { value: '-250' } });
    expect(mock.tuneCalls.at(-1)!.save).toBe(true);
  });
  it('goes back to normal with one button, both at once', async () => {
    render(TuneSection);
    await fireEvent.input(slider('Pitch'), { target: { value: '300' } });
    await fireEvent.click(within(screen.getByRole('group', { name: 'Tempo' })).getByRole('button', { name: '0.75×' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Back to normal' }));
    expect(mock.tune).toEqual({ tempo: 1000, pitch: 0 });
    expect(screen.queryByRole('button', { name: 'Back to normal' })).toBeNull();
  });
  it('keeps what it shows inside the limits and says so when the engine refuses', async () => {
    render(TuneSection);
    await tune.update({ tempo: 99_999, pitch: -99_999 }, false);
    expect(tune.settings).toEqual({ tempo: 2000, pitch: -1200 });
    mock.tuneSet = async () => {
      throw 'engine is not running';
    };
    await fireEvent.input(slider('Pitch'), { target: { value: '100' } });
    expect((await screen.findByRole('alert')).textContent).toContain('engine is not running');
  });
});
