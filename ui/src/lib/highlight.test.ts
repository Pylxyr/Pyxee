import { describe, expect, it } from 'vitest';
import { highlight } from './highlight';

const marked = (text: string, query: string) => highlight(text, query).filter((p) => p.hit).map((p) => p.text);

describe('highlight', () => {
  it('marks every word of the query, ignoring case, and gives the text back whole', () => {
    const pieces = highlight('Neon Harbor (Neon Mix)', 'neon harbor');
    expect(pieces.map((p) => p.text).join('')).toBe('Neon Harbor (Neon Mix)');
    expect(marked('Neon Harbor (Neon Mix)', 'neon harbor')).toEqual(['Neon', 'Harbor', 'Neon']);
  });

  it('ignores accents both ways and skips one-letter words and punctuation', () => {
    expect(marked('Café del Mar', 'cafe')).toEqual(['Café']);
    expect(marked('Cafe Society', 'café')).toEqual(['Cafe']);
    expect(marked('A Day in the Life', 'a, day')).toEqual(['Day']);
  });

  it('is one plain run with nothing to mark', () => {
    expect(highlight('Paper Planes', '')).toEqual([{ text: 'Paper Planes', hit: false }]);
    expect(highlight('Paper Planes', 'zz')).toEqual([{ text: 'Paper Planes', hit: false }]);
  });
});
