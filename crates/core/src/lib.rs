//! Pyxee core: queue, playback state machine and "what is audible" tracking.
//! Pure logic: no I/O, no audio hardware, no clocks, no randomness except a seeded generator.

pub mod credits;
pub mod heard;
pub mod history;
pub mod player;
pub mod queue;
pub mod recording;
pub mod track;

pub use heard::{Heard, HeardTracker};
pub use history::PlayCounter;
pub use player::{
    Command, Effect, EngineEvent, Failure, MAX_REVIVALS, Persisted, Player, REVIVAL_BACKOFF_MS,
    Revival, Snapshot, Transport,
};
pub use queue::{Entry, EntryId, Origin, Queue, Repeat, UndoKind};
pub use track::{Album, Track, TrackDetails, UNKNOWN_ARTIST, is_video_still};
