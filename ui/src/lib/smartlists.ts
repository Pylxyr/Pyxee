import type { SmartListIdDto } from './bindings/SmartListIdDto';

/**
 * The lists Library makes from the listener's own listening (`Library::smart_list` in Rust says which songs). Nothing
 * here is sent anywhere: the lists are worked out on this device from the likes, playlists and history it keeps.
 */
export const SMART_LISTS: Record<SmartListIdDto, { title: string; blurb: string; empty: string }> = {
  mostPlayed: { title: 'Your most played', blurb: 'The songs you come back to most.', empty: 'Songs you play more than once show up here.' },
  recentlyAdded: { title: 'Recently added', blurb: 'What you liked or put in a playlist lately.', empty: 'Like a song or add it to a playlist and it shows up here.' },
  likedUnplayed: { title: 'Liked, not played yet', blurb: 'Songs you liked and have not listened to since.', empty: 'Every song you liked has been played.' },
  forgotten: { title: 'Not played in a while', blurb: 'Old favourites you have not played for six months.', empty: 'Songs you played often but not for six months show up here.' },
};
