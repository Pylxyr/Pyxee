/** The parts of a video SponsorBlock can mark, with the words Settings uses for them (the API's own names are the keys). */
export const SPONSORBLOCK_CATEGORIES: { id: string; label: string; hint: string }[] = [
  { id: 'music_offtopic', label: 'Not music', hint: 'Talking, silence or a skit in the middle of a music video.' },
  { id: 'sponsor', label: 'Sponsor', hint: 'A paid promotion.' },
  { id: 'selfpromo', label: 'Self-promotion', hint: 'The artist or channel promoting itself or merchandise.' },
  { id: 'interaction', label: 'Subscribe reminder', hint: 'A plea to like, subscribe or follow.' },
  { id: 'intro', label: 'Intro', hint: 'An animation or title card before the song. Can be part of the song.' },
  { id: 'outro', label: 'Outro', hint: 'End cards and credits. Can be part of the song.' },
  { id: 'preview', label: 'Preview or recap', hint: 'A collage of what is coming, or of what came before.' },
  { id: 'filler', label: 'Tangent', hint: 'A part that is not needed to follow the video.' },
  { id: 'hook', label: 'Hook', hint: 'A teaser of what the video is about, said before it starts.' },
];

/** The server used when none is given. */
export const SPONSORBLOCK_DEFAULT_API = 'https://sponsor.ajay.app';
