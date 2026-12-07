//! Maps "frames the device has consumed" onto track boundaries, so the UI reflects what the
//! user can hear, not what the decoder has produced. The audio engine's producer registers
//! where each track starts/ends in the cumulative output stream; the device callback reports
//! how many frames it has consumed.
//!
//! A track usually plays at its own speed, so a frame of output is a frame of the song. Automix plays the end of a song
//! a little faster or slower to meet the next one's beat; the producer then says, with [`HeardTracker::track_timing`],
//! which frame of the song is heard at which output frame and at what speed, and positions stay in song time.

use crate::queue::EntryId;
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// The first sample of this track has reached the output.
    Audible(EntryId),
    /// The last sample of this track has been heard.
    Ended(EntryId),
}

#[derive(Debug)]
struct Span {
    id: EntryId,
    start: u64,
    end: Option<u64>,
    announced: bool,
    /// Where the song's own clock differs from the output's, oldest first (see `track_timing`).
    timing: VecDeque<Timing>,
}

/// From output frame `at` on, the song is at its frame `song` and moves `rate` song frames per output frame.
#[derive(Debug, Clone, Copy)]
struct Timing {
    at: u64,
    song: u64,
    rate: f64,
}

impl Span {
    /// How many frames of the song have been heard once `heard` output frames have.
    fn song_frames(&self, heard: u64) -> u64 {
        let Some(t) = self.timing.iter().rev().find(|t| t.at <= heard) else {
            return heard.saturating_sub(self.start);
        };
        t.song + ((heard - t.at) as f64 * t.rate).round() as u64
    }
}

#[derive(Debug, Default)]
pub struct HeardTracker {
    spans: VecDeque<Span>,
    latency_frames: u64,
    heard: u64,
}

impl HeardTracker {
    /// `latency_frames`: how long after being handed to the device a frame becomes audible.
    #[must_use]
    pub fn new(latency_frames: u64) -> Self {
        Self {
            latency_frames,
            ..Self::default()
        }
    }

    pub fn set_latency(&mut self, frames: u64) {
        self.latency_frames = frames;
    }

    /// Producer side: `id` begins at cumulative output frame `start_frame`.
    pub fn track_started(&mut self, id: EntryId, start_frame: u64) {
        self.spans.push_back(Span {
            id,
            start: start_frame,
            end: None,
            announced: false,
            timing: VecDeque::new(),
        });
    }

    /// Producer side: from cumulative output frame `at_frame` on, `id` is at frame `song_frame` of its song (counted
    /// from where it started) and moves `rate` song frames per output frame, until the next call. Without a call a
    /// track moves one frame per frame from its start. A rate that is not a positive number counts as 1.
    pub fn track_timing(&mut self, id: EntryId, at_frame: u64, song_frame: u64, rate: f64) {
        let rate = if rate.is_finite() && rate > 0.0 {
            rate
        } else {
            1.0
        };
        if let Some(s) = self
            .spans
            .iter_mut()
            .rev()
            .find(|s| s.id == id && s.end.is_none())
        {
            // A later call replaces what it overlaps (the producer never goes back, but be safe).
            while s.timing.back().is_some_and(|t| t.at >= at_frame) {
                s.timing.pop_back();
            }
            s.timing.push_back(Timing {
                at: at_frame,
                song: song_frame,
                rate,
            });
        }
    }

    /// Producer side: `id` ends (exclusive) at cumulative output frame `end_frame`.
    pub fn track_ended(&mut self, id: EntryId, end_frame: u64) {
        if let Some(s) = self
            .spans
            .iter_mut()
            .rev()
            .find(|s| s.id == id && s.end.is_none())
        {
            s.end = Some(end_frame);
        }
    }

    /// Producer side: `id` stopped producing audio at `at_frame` (decode error, expired URL).
    /// A track that produced nothing is dropped without ever being announced; one that produced
    /// audio ends there, so the tracks queued behind it are not blocked.
    pub fn track_failed(&mut self, id: EntryId, at_frame: u64) {
        let Some(i) = self
            .spans
            .iter()
            .rposition(|s| s.id == id && s.end.is_none())
        else {
            return;
        };
        if self.spans[i].start >= at_frame && !self.spans[i].announced {
            self.spans.remove(i);
        } else {
            self.spans[i].end = Some(at_frame);
        }
    }

    /// Forget everything queued (stop, seek or skip flushed the engine). Counting continues from `consumed`.
    pub fn reset(&mut self, consumed_total: u64) {
        self.spans.clear();
        self.heard = consumed_total.saturating_sub(self.latency_frames);
    }

    /// Device side: `consumed_total` frames have been taken by the device so far.
    pub fn advance(&mut self, consumed_total: u64) -> Vec<Heard> {
        // The device's latency estimate changes from callback to callback, so `consumed - latency`
        // can step backwards. What has been heard cannot un-happen: never let it decrease.
        self.heard = self
            .heard
            .max(consumed_total.saturating_sub(self.latency_frames));
        let mut out = Vec::new();
        // Timing that the heard point has moved past is no longer needed, except the last of it.
        let heard = self.heard;
        for span in &mut self.spans {
            while span.timing.get(1).is_some_and(|t| t.at <= heard) {
                span.timing.pop_front();
            }
        }
        while let Some(front) = self.spans.front_mut() {
            if !front.announced && self.heard > front.start {
                front.announced = true;
                out.push(Heard::Audible(front.id));
            }
            match front.end {
                Some(end) if self.heard >= end => {
                    if !front.announced {
                        out.push(Heard::Audible(front.id));
                    }
                    out.push(Heard::Ended(front.id));
                    self.spans.pop_front();
                }
                _ => break,
            }
        }
        out
    }

    /// The audible track and how many frames of it have been heard.
    #[must_use]
    pub fn position(&self) -> Option<(EntryId, u64)> {
        let f = self.spans.front()?;
        f.announced.then(|| (f.id, f.song_frames(self.heard)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u64) -> EntryId {
        EntryId(n)
    }

    #[test]
    fn nothing_is_audible_until_consumed() {
        let mut t = HeardTracker::new(0);
        t.track_started(id(1), 0);
        t.track_ended(id(1), 1000);
        t.track_started(id(2), 1000);
        t.track_ended(id(2), 2500);
        assert!(t.advance(0).is_empty(), "produced but not consumed");
        assert_eq!(t.advance(480), vec![Heard::Audible(id(1))]);
        assert_eq!(t.position(), Some((id(1), 480)));
    }

    #[test]
    fn boundary_inside_one_callback_reports_end_then_start_in_order() {
        let mut t = HeardTracker::new(0);
        t.track_started(id(1), 0);
        t.track_ended(id(1), 1000);
        t.track_started(id(2), 1000);
        t.advance(900);
        let ev = t.advance(1100);
        assert_eq!(ev, vec![Heard::Ended(id(1)), Heard::Audible(id(2))]);
        assert_eq!(t.position(), Some((id(2), 100)));
    }

    #[test]
    fn output_latency_delays_what_is_reported() {
        let mut t = HeardTracker::new(300);
        t.track_started(id(1), 0);
        assert!(
            t.advance(300).is_empty(),
            "300 frames consumed but still in the device pipeline"
        );
        assert_eq!(t.advance(301), vec![Heard::Audible(id(1))]);
    }

    #[test]
    fn track_still_playing_has_no_end_yet() {
        let mut t = HeardTracker::new(0);
        t.track_started(id(1), 0);
        assert_eq!(t.advance(50), vec![Heard::Audible(id(1))]);
        assert_eq!(t.advance(10_000), [] as [Heard; 0]);
        t.track_ended(id(1), 12_000);
        assert_eq!(t.advance(12_000), vec![Heard::Ended(id(1))]);
    }

    #[test]
    fn very_short_track_still_announces_before_ending() {
        let mut t = HeardTracker::new(0);
        t.track_started(id(1), 0);
        t.track_ended(id(1), 0);
        assert_eq!(
            t.advance(10),
            vec![Heard::Audible(id(1)), Heard::Ended(id(1))]
        );
    }

    #[test]
    fn a_track_that_dies_mid_stream_ends_there_and_does_not_block_the_next() {
        let mut t = HeardTracker::new(0);
        t.track_started(id(1), 0);
        t.track_failed(id(1), 500);
        t.track_started(id(2), 500);
        t.track_ended(id(2), 900);
        assert_eq!(t.advance(100), vec![Heard::Audible(id(1))]);
        assert_eq!(
            t.advance(600),
            vec![Heard::Ended(id(1)), Heard::Audible(id(2))]
        );
        assert_eq!(t.advance(900), vec![Heard::Ended(id(2))]);
    }

    #[test]
    fn a_track_that_failed_before_any_audio_is_never_announced() {
        let mut t = HeardTracker::new(0);
        t.track_started(id(1), 0);
        t.track_failed(id(1), 0);
        t.track_started(id(2), 0);
        t.track_ended(id(2), 400);
        assert_eq!(t.advance(10), vec![Heard::Audible(id(2))]);
    }

    #[test]
    fn reset_drops_pending_tracks() {
        let mut t = HeardTracker::new(0);
        t.track_started(id(1), 0);
        t.track_ended(id(1), 1000);
        t.reset(200);
        assert_eq!(t.advance(5000), [] as [Heard; 0]);
        assert_eq!(t.position(), None);
    }

    #[test]
    fn a_latency_estimate_that_jumps_up_never_moves_heard_backwards_or_underflows() {
        let mut t = HeardTracker::new(100);
        t.track_started(id(1), 500);
        assert_eq!(t.advance(700), vec![Heard::Audible(id(1))]); // heard 600
        assert_eq!(t.position(), Some((id(1), 100)));
        // The next callback estimates a much larger latency: consumed - latency is 410, before the
        // track even started. That used to underflow `heard - start`.
        t.set_latency(300);
        assert_eq!(t.advance(710), [] as [Heard; 0]);
        assert_eq!(t.position(), Some((id(1), 100)), "held, not rewound");
        // Once the estimate catches up, time moves on again.
        t.advance(1000);
        assert_eq!(t.position(), Some((id(1), 200)));
    }

    #[test]
    fn a_falling_latency_estimate_moves_heard_forward_and_ends_tracks_on_time() {
        let mut t = HeardTracker::new(400);
        t.track_started(id(1), 0);
        t.track_ended(id(1), 1000);
        t.advance(900); // heard 500
        t.set_latency(0);
        assert_eq!(
            t.advance(1000),
            vec![Heard::Ended(id(1))],
            "with no latency left, 1000 consumed is 1000 heard"
        );
    }

    #[test]
    fn a_track_that_runs_faster_counts_in_song_time() {
        let mut t = HeardTracker::new(0);
        t.track_started(id(1), 0);
        // Normal speed for 1000 frames, then 1.05 song frames per output frame.
        t.track_timing(id(1), 1000, 1000, 1.05);
        t.advance(500);
        assert_eq!(t.position(), Some((id(1), 500)));
        t.advance(3000);
        assert_eq!(t.position(), Some((id(1), 1000 + 2100)));
        // Back to normal at output frame 5000, where the song is at 1000 + 4000 * 1.05 = 5200.
        t.track_timing(id(1), 5000, 5200, 1.0);
        t.advance(6000);
        assert_eq!(t.position(), Some((id(1), 6200)));
    }

    #[test]
    fn a_track_can_start_part_way_into_its_song() {
        // Automix starts the next song where its sound begins: 1.5 s (72 000 frames) in.
        let mut t = HeardTracker::new(0);
        t.track_started(id(1), 0);
        t.track_ended(id(1), 1000);
        t.track_started(id(2), 1000);
        t.track_timing(id(2), 1000, 72_000, 1.0);
        t.advance(1100);
        assert_eq!(t.position(), Some((id(2), 72_100)));
        // Bad rates count as normal speed; timing for a track that is not there is ignored.
        t.track_timing(id(2), 1200, 72_200, f64::NAN);
        t.track_timing(id(9), 1200, 5, 2.0);
        t.advance(1300);
        assert_eq!(t.position(), Some((id(2), 72_300)));
    }

    #[test]
    fn timing_the_heard_point_has_passed_is_dropped_but_the_last_is_kept() {
        let mut t = HeardTracker::new(0);
        t.track_started(id(1), 0);
        for k in 1..=100u64 {
            t.track_timing(id(1), k * 100, k * 110, 1.1);
        }
        t.advance(10_050);
        assert_eq!(t.spans[0].timing.len(), 1);
        assert_eq!(t.position(), Some((id(1), 11_000 + 55)));
    }

    #[test]
    fn reset_may_lower_heard_because_the_counting_restarts() {
        let mut t = HeardTracker::new(0);
        t.track_started(id(1), 0);
        t.advance(5_000);
        t.reset(0);
        t.track_started(id(2), 0);
        assert_eq!(t.advance(10), vec![Heard::Audible(id(2))]);
        assert_eq!(t.position(), Some((id(2), 10)));
    }
}
