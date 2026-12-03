import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/svelte';
import SponsorBlockSection from './SponsorBlockSection.svelte';
import { sponsorBlock } from '$lib/sponsorblock.svelte';
import { MockBackend } from '$lib/mock';

let mock: MockBackend;

beforeEach(async () => {
  mock = new MockBackend();
  sponsorBlock.settings = { enabled: false, categories: ['music_offtopic', 'sponsor', 'selfpromo', 'interaction'], apiUrl: '' };
  sponsorBlock.error = null;
  await sponsorBlock.init(mock);
});

const master = () => screen.getByRole('checkbox', { name: /Skip the parts that are not the song/ }) as HTMLInputElement;

describe('SponsorBlockSection', () => {
  it('is off by default and shows nothing else until it is turned on', () => {
    render(SponsorBlockSection);
    expect(master().checked).toBe(false);
    expect(screen.queryByRole('checkbox', { name: 'Sponsor' })).toBeNull();
    expect(screen.queryByRole('textbox', { name: 'SponsorBlock server' })).toBeNull();
  });
  it('turns on, and shows the categories with the music ones checked', async () => {
    render(SponsorBlockSection);
    await fireEvent.click(master());
    expect(mock.sponsorBlock.enabled).toBe(true);
    const box = (n: string) => screen.getByRole('checkbox', { name: n }) as HTMLInputElement;
    expect(box('Not music').checked).toBe(true);
    expect(box('Sponsor').checked).toBe(true);
    expect(box('Intro').checked).toBe(false);
    expect(screen.getAllByRole('checkbox')).toHaveLength(10);
  });
  it('saves each category change', async () => {
    render(SponsorBlockSection);
    await fireEvent.click(master());
    await fireEvent.click(screen.getByRole('checkbox', { name: 'Intro' }));
    expect(mock.sponsorBlock.categories).toContain('intro');
    await fireEvent.click(screen.getByRole('checkbox', { name: 'Sponsor' }));
    expect(mock.sponsorBlock.categories).not.toContain('sponsor');
    expect(mock.sponsorBlockCalls.length).toBe(3);
  });
  it('saves a server address, and says so when it is refused and keeps the old one', async () => {
    render(SponsorBlockSection);
    await fireEvent.click(master());
    const input = screen.getByRole('textbox', { name: 'SponsorBlock server' }) as HTMLInputElement;
    await fireEvent.input(input, { target: { value: 'https://sb.example.org/' } });
    await fireEvent.change(input);
    expect(mock.sponsorBlock.apiUrl).toBe('https://sb.example.org');
    await fireEvent.input(input, { target: { value: 'http://sb.example.org' } });
    await fireEvent.change(input);
    expect((await screen.findByRole('alert')).textContent).toMatch(/https/);
    expect(mock.sponsorBlock.apiUrl).toBe('https://sb.example.org');
  });
  it('names the project the segments come from', () => {
    render(SponsorBlockSection);
    expect(screen.getByText(/sponsor\.ajay\.app/)).toBeTruthy();
    expect(screen.getByText(/YumaPlayer/)).toBeTruthy();
  });
});
