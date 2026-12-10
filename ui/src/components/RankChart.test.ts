import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import RankChart from './RankChart.svelte';
import { DEMO_TRACKS } from '$lib/mock';

const five = DEMO_TRACKS.slice(0, 5);
const chart = () => screen.getByRole('list', { name: 'Top songs' });

describe('a chart that fills a given height (beside an artist\'s picture)', () => {
  it('shares the height among its rows, with the cover and rank sized to a row', () => {
    render(RankChart, { tracks: five, label: 'Top songs', onplay: () => {}, fit: 298 });
    const ol = chart();
    expect(ol.hasAttribute('data-fit')).toBe(true);
    // 5 rows and 4 gaps of 2 px: 58 px a row, a 46 px cover.
    expect(ol.style.getPropertyValue('--row-h')).toBe('58px');
    expect(ol.style.getPropertyValue('--art')).toBe('46px');
  });

  it('keeps its own size when the rows would be too small to read, or no height is given', () => {
    const { unmount } = render(RankChart, { tracks: five, label: 'Top songs', onplay: () => {}, fit: 150 });
    expect(chart().hasAttribute('data-fit')).toBe(false);
    unmount();
    render(RankChart, { tracks: five, label: 'Top songs', onplay: () => {} });
    expect(chart().hasAttribute('data-fit')).toBe(false);
    expect(chart().style.getPropertyValue('--row-h')).toBe('');
  });
});
