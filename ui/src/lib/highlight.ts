/** A run of a title: either plain text or a word of the query it matched. */
export interface Piece {
  text: string;
  hit: boolean;
}

const fold = (s: string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

/**
 * Splits `text` into runs, marking where a word of `query` (two letters or more) appears, ignoring case and accents
 * ("cafe" marks "Café"). The runs joined give back `text` exactly. With no usable word, one plain run.
 */
export function highlight(text: string, query: string): Piece[] {
  const words = [...new Set(fold(query).split(/[\s\p{P}]+/u).filter((w) => w.length >= 2))];
  if (words.length === 0 || !text) return [{ text, hit: false }];
  // Accents fold one character at a time here, so the folded title lines up with the original letter for letter.
  const chars = [...text];
  const folded = chars.map((c) => fold(c));
  const flat = folded.join('');
  // Where each original character starts in the folded string.
  const starts: number[] = [];
  let at = 0;
  for (const f of folded) {
    starts.push(at);
    at += f.length;
  }
  const hit = new Array<boolean>(chars.length).fill(false);
  for (const w of words) {
    let from = flat.indexOf(w);
    while (from !== -1) {
      const end = from + w.length;
      starts.forEach((s, i) => {
        if (s >= from && s < end) hit[i] = true;
      });
      from = flat.indexOf(w, end);
    }
  }
  const pieces: Piece[] = [];
  chars.forEach((c, i) => {
    const last = pieces.at(-1);
    if (last && last.hit === hit[i]) last.text += c;
    else pieces.push({ text: c, hit: hit[i]! });
  });
  return pieces;
}
