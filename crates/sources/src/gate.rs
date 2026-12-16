//! Paces yt-dlp so normal use cannot trip `YouTube`'s rate limit.
//!
//! Search, resolve, prefetch and radio each run on their own thread, so without this they all
//! start yt-dlp at once, and every yt-dlp run makes several requests of its own. The gate makes
//! them take turns instead:
//!
//! * **One run at a time.** Others wait in line.
//! * **A quiet gap** (`min_gap`) after each run ends before the next may start.
//! * **A shorter gap for what the listener waits for** (`interactive_gap`): a search or the song just picked starts
//!   after a quarter of a second, not a second. Background work keeps the full gap.
//! * **An hourly budget** (`hourly_budget`): `YouTube`'s limit is a count per hour (yt-dlp's wiki puts it near 300
//!   videos an hour for a guest), not a gap between two requests, so the gap alone cannot keep a long burst under it.
//!   Runs, and the requests that ask `YouTube`'s player for a song (see [`Gate::player`]), are counted over a rolling
//!   hour. Once half the budget is used, background runs are spaced out to the hourly
//!   rate (a run every 24 s for 150 an hour); once all of it is used, background runs are refused until the hour has
//!   room again. What the listener asks for is never refused by the budget (it still counts).
//! * **A cooldown** after a rate-limit answer: for `cooldown`, new runs are refused at once with
//!   `SourceError::RateLimited` (the player already treats that as transient: it shows "rate
//!   limited" with a Retry instead of skipping songs, and a failed prefetch is not retried). This
//!   is what stops a retry storm: queued callers are refused too, they do not each hit the server.
//!   The cooldown **doubles** each time the next run after one is rate limited again (up to
//!   `max_cooldown`), and starts over from `cooldown` after a run that succeeds. A flagged IP is
//!   therefore probed less and less often instead of every two minutes for as long as it lasts.
//! * **Newest waiter first.** Serving the newest request first means the song the listener landed
//!   on is resolved before the stale ones, instead of behind all of them.
//! * **Skipped songs leave the line.** A caller that registered [`abandon_when`] and is still
//!   waiting leaves the line once the condition holds (the listener moved on), without ever
//!   running yt-dlp: skipping through songs does not make the one landed on wait behind a run
//!   for every song passed. A run that has started is never interrupted.
//!
//! Each `YtDlpSource` owns its gate (not a global), so tests cannot affect one another.

use crate::SourceError;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Waits shorter than this are not worth a log line.
const LOG_WAITS_OVER: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateConfig {
    /// Quiet time after one yt-dlp run ends before the next may start.
    pub min_gap: Duration,
    /// The quiet time before a run the listener is waiting for (see [`Priority::Interactive`]). Never longer than
    /// `min_gap`.
    pub interactive_gap: Duration,
    /// How many runs a rolling `budget_window` may hold before background runs are refused (0: no budget).
    pub hourly_budget: u32,
    /// The window the budget is counted over.
    pub budget_window: Duration,
    /// How long new runs are refused after a rate-limit answer. Zero disables the cooldown.
    pub cooldown: Duration,
    /// The longest a cooldown may grow to when rate limits keep coming back. At or below `cooldown`: it never grows.
    pub max_cooldown: Duration,
}

impl GateConfig {
    /// What the app uses: 1 s between runs (a quarter of a second before one the listener waits for), 150 runs an
    /// hour for background work, 2 minutes of refusals after a rate limit, doubling each time it happens again in a row
    /// (2, 4, 8, 16 minutes) up to 30 minutes.
    pub const DEFAULT: Self = Self {
        min_gap: Duration::from_secs(1),
        interactive_gap: Duration::from_millis(250),
        hourly_budget: 150,
        budget_window: Duration::from_hours(1),
        cooldown: Duration::from_mins(2),
        max_cooldown: Duration::from_mins(30),
    };
    /// No pacing at all (still one run at a time). For tests that are not about pacing.
    pub const NONE: Self = Self {
        min_gap: Duration::ZERO,
        interactive_gap: Duration::ZERO,
        hourly_budget: 0,
        budget_window: Duration::from_hours(1),
        cooldown: Duration::ZERO,
        max_cooldown: Duration::ZERO,
    };
}

impl Default for GateConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// How urgent a run is. It sets the order of the line and how long the quiet gap before the run is (shorter for what
/// the listener waits for), and only background work is held back by the hourly budget. The cooldown after a rate limit
/// is the same for both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    /// Something the person is waiting for: a search, the song they just picked.
    Interactive,
    /// Work nobody is waiting for yet: shelves, similar songs, the next song's address.
    Background,
}

thread_local! {
    static CURRENT: std::cell::Cell<Priority> = const { std::cell::Cell::new(Priority::Interactive) };
}

/// Runs `f`; every gated run it starts on this thread waits as [`Priority::Background`].
pub fn background<T>(f: impl FnOnce() -> T) -> T {
    struct Restore(Priority);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.with(|c| c.set(self.0));
        }
    }
    let _restore = Restore(CURRENT.with(|c| c.replace(Priority::Background)));
    f()
}

type Abandon = Box<dyn Fn() -> bool>;

thread_local! {
    static ABANDON: RefCell<Option<Abandon>> = const { RefCell::new(None) };
}

/// How often a caller waiting in line looks at its [`abandon_when`] condition.
const ABANDON_POLL: Duration = Duration::from_millis(100);

/// Runs `f`; a gated run it starts on this thread leaves the line, with an error and without running, when `stale()`
/// holds while it is still waiting for its turn.
pub fn abandon_when<T>(stale: impl Fn() -> bool + 'static, f: impl FnOnce() -> T) -> T {
    struct Restore(Option<Abandon>);
    impl Drop for Restore {
        fn drop(&mut self) {
            ABANDON.with(|a| *a.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(ABANDON.with(|a| a.borrow_mut().replace(Box::new(stale))));
    f()
}

fn abandoned() -> bool {
    ABANDON.with(|a| a.borrow().as_ref().is_some_and(|stale| stale()))
}

fn current_priority() -> Priority {
    CURRENT.with(std::cell::Cell::get)
}

/// Whether gated work started on this thread now waits as background work (inside [`background`]).
#[must_use]
pub fn in_background() -> bool {
    current_priority() == Priority::Background
}

/// How long to stay quiet after the `strikes`-th rate limit in a row (0 for the first): `base`, then twice that, and so
/// on, never more than `max` (and never less than `base`). Shared with the search suggestions' own back-off.
pub(crate) fn escalate(base: Duration, max: Duration, strikes: u32) -> Duration {
    base.saturating_mul(1u32 << strikes.min(16))
        .min(max.max(base))
}

/// How many refused requests (HTTP 403) in a row, with no success between them, count as `YouTube` refusing this
/// client or network altogether: from then on the gate behaves as after a rate limit.
const FORBIDDEN_LIMIT: u32 = 3;

/// The time from `now` until `until`, when that is still ahead.
fn left(until: Option<Instant>, now: Instant) -> Option<Duration> {
    until
        .and_then(|t| t.checked_duration_since(now))
        .filter(|d| !d.is_zero())
}

/// How one gated run ended, as far as the pacing cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// It worked: a cooldown that was growing starts over.
    Succeeded,
    /// `YouTube` said slow down: a cooldown starts (or grows).
    RateLimited,
    /// `YouTube` refused one request (HTTP 403). One such answer can be about that song alone, so it starts no
    /// cooldown; `FORBIDDEN_LIMIT` in a row, with no success between, are treated like a rate limit.
    Forbidden,
    /// Any other error (offline, song unavailable, ...): says nothing about whether the limit has lifted.
    Failed,
}

#[derive(Default)]
struct State {
    /// A run (or a caller about to start one) owns the slot.
    busy: bool,
    next_ticket: u64,
    /// Tickets of callers in line, oldest first. Interactive callers are served before background ones, and
    /// within each kind the newest is served first.
    waiting: Vec<(u64, Priority)>,
    /// The ticket the slot was handed to.
    granted: Option<u64>,
    /// When the previous run ended; the next one starts a gap after it (which gap depends on who is asking).
    last_end: Option<Instant>,
    /// When recent runs started, oldest first, within the budget window (kept only when there is a budget).
    started: VecDeque<Instant>,
    attempts: VecDeque<(Instant, bool)>,
    refused: VecDeque<Instant>,
    background_until: Option<Instant>,
    /// Set by a rate limit answered to a yt-dlp run: every request waits.
    cooldown_until: Option<Instant>,
    /// Set by yt-dlp runs refused (HTTP 403) [`FORBIDDEN_LIMIT`] times in a row: only yt-dlp runs wait. A direct request
    /// asks other clients, which rest on their own when they are refused, so it keeps its turn.
    runs_until: Option<Instant>,
    /// Set by a rate limit answered to a direct request (`YouTube`'s own endpoints): only direct requests wait. yt-dlp
    /// asks other clients from other code paths, so it is the next option, and it keeps its turn until it is limited too.
    direct_until: Option<Instant>,
    /// Rate limits in a row, with no successful run between them. Sets how long the next cooldown is.
    strikes: u32,
    /// Refused requests (403) in a row, with no successful run between them.
    forbidden_in_a_row: u32,
}

impl State {
    fn trim(&mut self, now: Instant) {
        while self
            .attempts
            .front()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) >= Duration::from_hours(1))
        {
            self.attempts.pop_front();
        }
        while self
            .refused
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= Duration::from_hours(1))
        {
            self.refused.pop_front();
        }
    }

    /// Time left on the cooldown that holds back a direct request, if one is on. A media host limiting downloads
    /// (see `pyxee_net::media_get`) is not one: it holds back media downloads only.
    fn cooling(&self, now: Instant) -> Option<Duration> {
        left(self.cooldown_until.max(self.direct_until), now)
    }

    /// Time left on the cooldown that holds back a yt-dlp run, if one is on.
    fn cooling_runs(&self, now: Instant) -> Option<Duration> {
        left(self.cooldown_until.max(self.runs_until), now)
    }

    /// How long the caller that owns the slot must still wait before it may start, given the gap that applies to it.
    fn pause(&self, now: Instant, gap: Duration) -> Duration {
        self.last_end
            .map_or(Duration::ZERO, |t| (t + gap).saturating_duration_since(now))
    }

    /// Runs started within the budget window.
    fn used(&mut self, now: Instant, cfg: GateConfig) -> usize {
        while self
            .started
            .pop_front_if(|&mut t| now.saturating_duration_since(t) >= cfg.budget_window)
            .is_some()
        {}
        self.started.len()
    }

    /// The quiet time that applies to a caller of this priority: short for the listener's own requests; for background
    /// work the full gap, stretched to the budget's pace once half the budget is used.
    fn gap_for(&mut self, now: Instant, cfg: GateConfig, priority: Priority) -> Duration {
        match priority {
            Priority::Interactive => cfg.interactive_gap.min(cfg.min_gap),
            Priority::Background => {
                let budget = cfg.hourly_budget as usize;
                if budget > 0 && self.used(now, cfg) * 2 >= budget {
                    cfg.min_gap.max(cfg.budget_window / cfg.hourly_budget)
                } else {
                    cfg.min_gap
                }
            }
        }
    }

    /// Background work has used the whole budget: it is refused until the oldest run leaves the window.
    fn over_budget(&mut self, now: Instant, cfg: GateConfig, priority: Priority) -> bool {
        priority == Priority::Background
            && cfg.hourly_budget > 0
            && self.used(now, cfg) >= cfg.hourly_budget as usize
    }

    /// A run starts now: it counts against the budget.
    fn record_start(&mut self, now: Instant, cfg: GateConfig) {
        if cfg.hourly_budget > 0 {
            self.used(now, cfg);
            self.started.push_back(now);
        }
    }

    /// A run ended: record the gap (and the cooldown after a rate limit, returning how long it is).
    fn finished(&mut self, now: Instant, cfg: GateConfig, outcome: Outcome) -> Option<Duration> {
        self.last_end = Some(now);
        let forbidden = outcome == Outcome::Forbidden;
        let outcome = match outcome {
            Outcome::Forbidden => {
                self.forbidden_in_a_row = self.forbidden_in_a_row.saturating_add(1);
                if self.forbidden_in_a_row >= FORBIDDEN_LIMIT {
                    Outcome::RateLimited
                } else {
                    Outcome::Failed
                }
            }
            Outcome::Succeeded => {
                self.forbidden_in_a_row = 0;
                Outcome::Succeeded
            }
            other => other,
        };
        match outcome {
            Outcome::RateLimited if !cfg.cooldown.is_zero() => {
                let pause = escalate(cfg.cooldown, cfg.max_cooldown, self.strikes);
                self.strikes = self.strikes.saturating_add(1);
                let until = Some(now + pause);
                if forbidden {
                    self.runs_until = self.runs_until.max(until);
                } else {
                    self.cooldown_until = self.cooldown_until.max(until);
                }
                Some(pause)
            }
            Outcome::Succeeded => {
                self.strikes = 0;
                None
            }
            _ => None,
        }
    }

    /// Gives the slot to the newest interactive waiter (else the newest background one), or frees it. Returns whether
    /// someone was woken.
    fn pass_on(&mut self) -> bool {
        let pick = self
            .waiting
            .iter()
            .rposition(|(_, p)| *p == Priority::Interactive)
            .or_else(|| self.waiting.len().checked_sub(1));
        if let Some(i) = pick {
            let (next, _) = self.waiting.remove(i);
            self.granted = Some(next); // `busy` stays set: nobody can jump the line
            true
        } else {
            self.busy = false;
            false
        }
    }
}

pub struct Gate {
    cfg: GateConfig,
    state: Mutex<State>,
    turn: Condvar,
}

/// Held while a run is in progress; dropping it ends the run.
struct Permit<'a> {
    gate: &'a Gate,
    outcome: Outcome,
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let mut st = self.gate.lock();
        let cooldown = st.finished(Instant::now(), self.gate.cfg, self.outcome);
        if let Some(pause) = cooldown {
            log::warn!(
                "yt-dlp was rate limited ({} in a row): new runs are refused for {pause:?}",
                st.strikes
            );
        }
        self.gate.release(st);
    }
}

impl Gate {
    #[must_use]
    pub fn new(cfg: GateConfig) -> Self {
        Self {
            cfg,
            state: Mutex::new(State::default()),
            turn: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn release(&self, mut st: MutexGuard<'_, State>) {
        let woke = st.pass_on();
        drop(st);
        if woke {
            self.turn.notify_all();
        }
    }

    fn refuse(what: &str, left: Duration) -> SourceError {
        log::info!("yt-dlp {what} refused: rate-limit cooldown, {left:?} left");
        SourceError::RateLimited
    }

    fn refuse_budget(what: &str, cfg: GateConfig) -> SourceError {
        log::info!(
            "yt-dlp {what} refused: background runs have used the budget of {} an hour",
            cfg.hourly_budget
        );
        SourceError::RateLimited
    }

    /// Runs `f` (one yt-dlp run) when it is this caller's turn. During a cooldown it returns
    /// `RateLimited` at once without calling `f`. If `f` itself returns `RateLimited`, the
    /// cooldown starts. `what` names the operation in logs (never put URLs or secrets in it).
    pub fn run<T>(
        &self,
        what: &str,
        f: impl FnOnce() -> Result<T, SourceError>,
    ) -> Result<T, SourceError> {
        let mut permit = self.enter(what)?;
        let out = f();
        permit.outcome = match &out {
            Ok(_) => Outcome::Succeeded,
            Err(SourceError::RateLimited) => Outcome::RateLimited,
            Err(SourceError::Forbidden) => Outcome::Forbidden,
            Err(_) => Outcome::Failed,
        };
        out
    }

    /// Runs `f`, one request that is not a yt-dlp run (a request to `YouTube`'s own endpoints): at once, with no turn,
    /// no quiet gap and no place in the budget, because it is a single request and nothing like the several a yt-dlp
    /// run makes. It is still refused during a cooldown, and a rate limit in its answer starts one, so a burst of these
    /// cannot keep hitting a limit that was just answered.
    pub fn direct<T>(
        &self,
        what: &str,
        f: impl FnOnce() -> Result<T, SourceError>,
    ) -> Result<T, SourceError> {
        if let Some(left) = self.lock().cooling(Instant::now()) {
            return Err(Self::refuse(what, left));
        }
        let out = f();
        let outcome = match &out {
            Ok(_) => Outcome::Succeeded,
            Err(SourceError::RateLimited) => Outcome::RateLimited,
            Err(SourceError::Forbidden) => Outcome::Forbidden,
            Err(_) => Outcome::Failed,
        };
        let mut st = self.lock();
        // Not a yt-dlp run: the gap after the last one is not its to move, nor is the cooldown that holds back runs.
        let (last_end, runs_until) = (st.last_end, st.cooldown_until);
        if let Some(pause) = st.finished(Instant::now(), self.cfg, outcome) {
            st.direct_until = st.direct_until.max(st.cooldown_until);
            st.cooldown_until = runs_until;
            log::warn!(
                "{what} was rate limited ({} in a row): direct requests are refused for {pause:?}; yt-dlp may still be tried",
                st.strikes
            );
        }
        st.last_end = last_end;
        out
    }

    /// [`direct`](Self::direct) for a request to `YouTube`'s player: the one `YouTube` counts per hour. It takes no turn
    /// and waits for nothing, but it counts `requests` against the hourly budget like a yt-dlp run does, and background
    /// work is refused (as `RateLimited`, with no cooldown) once the budget is used. What the listener asks for is
    /// never refused by the budget (it still counts).
    pub fn player<T>(
        &self,
        what: &str,
        requests: u32,
        f: impl FnOnce() -> Result<T, SourceError>,
    ) -> Result<T, SourceError> {
        {
            let mut st = self.lock();
            let now = Instant::now();
            st.trim(now);
            if let Some(left) = st.cooling(now) {
                st.refused.push_back(now);
                return Err(Self::refuse(what, left));
            }
            if current_priority() == Priority::Background
                && st.background_until.is_some_and(|t| t > now)
            {
                st.refused.push_back(now);
                return Err(Self::refuse_budget(what, self.cfg));
            }
            let limit = self.cfg.hourly_budget as usize;
            if current_priority() == Priority::Background
                && limit > 0
                && st.used(now, self.cfg).saturating_add(requests as usize) > limit
            {
                st.refused.push_back(now);
                if st.started.len() >= limit {
                    st.background_until = st
                        .started
                        .get(st.started.len() - limit)
                        .map(|t| *t + self.cfg.budget_window);
                }
                return Err(Self::refuse_budget(what, self.cfg));
            }
            for _ in 0..requests {
                st.attempts.push_back((now, what == "retry"));
                st.record_start(now, self.cfg);
            }
        }
        self.direct(what, f)
    }

    pub(crate) fn retry_after(&self, seconds: u64) {
        let mut st = self.lock();
        let jitter = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_millis();
        let until = Instant::now()
            + Duration::from_secs(seconds.min(86_400))
            + Duration::from_millis(u64::from(jitter) + 1);
        // A `Retry-After` from `YouTube`'s own endpoint: it holds back direct requests (see `direct_until`).
        st.direct_until = Some(st.direct_until.map_or(until, |old| old.max(until)));
    }

    pub(crate) fn pause_background(&self, wait: Duration) {
        let mut st = self.lock();
        let until = Instant::now() + wait;
        st.background_until = Some(st.background_until.map_or(until, |old| old.max(until)));
    }

    pub(crate) fn status(&self) -> String {
        let mut st = self.lock();
        let now = Instant::now();
        st.trim(now);
        let mut line = format!(
            "YouTube · last hour · {} player requests · {} refused · {} retried",
            st.attempts.len(),
            st.refused.len(),
            st.attempts.iter().filter(|(_, retry)| *retry).count()
        );
        let mins = |until: Instant| (until - now).as_millis().div_ceil(60_000);
        if let Some(until) = st.cooldown_until.max(st.direct_until).filter(|t| *t > now) {
            line = format!(
                "YouTube asked Pyxee to slow down. Searches and new songs resume in {} min. {line}",
                mins(until)
            );
        } else if let Some(until) = st.runs_until.filter(|t| *t > now) {
            line = format!(
                "YouTube refused several yt-dlp requests. yt-dlp is tried again in {} min. {line}",
                mins(until)
            );
        } else if let Some(until) = st.background_until.filter(|t| *t > now) {
            line = format!(
                "Pyxee used its hourly allowance. Background work resumes in {} min. {line}",
                mins(until)
            );
        }
        line
    }

    fn enter(&self, what: &str) -> Result<Permit<'_>, SourceError> {
        let queued_at = Instant::now();
        let mut st = self.lock();
        if let Some(left) = st.cooling_runs(queued_at) {
            return Err(Self::refuse(what, left));
        }
        let mut ahead = 0;
        if st.busy {
            let me = st.next_ticket;
            st.next_ticket += 1;
            st.waiting.push((me, current_priority()));
            ahead = st.waiting.len();
            while st.granted != Some(me) {
                let (guard, _) = self
                    .turn
                    .wait_timeout(st, ABANDON_POLL)
                    .unwrap_or_else(PoisonError::into_inner);
                st = guard;
                if st.granted != Some(me) && abandoned() {
                    st.waiting.retain(|(ticket, _)| *ticket != me);
                    log::debug!("yt-dlp {what} left the line: no longer wanted");
                    return Err(SourceError::Failed("no longer needed".into()));
                }
            }
            st.granted = None;
        } else {
            st.busy = true;
        }
        // We own the slot. A rate limit may have been answered while we waited: do not start
        // another run into it, pass the slot on (the next waiter is refused the same way).
        if let Some(left) = st.cooling_runs(Instant::now()) {
            self.release(st);
            return Err(Self::refuse(what, left));
        }
        let now = Instant::now();
        let priority = current_priority();
        if st.over_budget(now, self.cfg, priority) {
            self.release(st);
            return Err(Self::refuse_budget(what, self.cfg));
        }
        let gap = st.gap_for(now, self.cfg, priority);
        let pause = st.pause(now, gap);
        st.record_start(now + pause, self.cfg);
        drop(st);
        if !pause.is_zero() {
            thread::sleep(pause);
        }
        let waited = queued_at.elapsed();
        if waited >= LOG_WAITS_OVER {
            log::info!(
                "yt-dlp {what} waited {waited:?} for its turn ({ahead} in line when it queued)"
            );
        }
        Ok(Permit {
            gate: self,
            // Until `run` knows better (a run that panics counts as failed).
            outcome: Outcome::Failed,
        })
    }

    /// Callers currently in line (for tests).
    #[cfg(test)]
    fn queued(&self) -> usize {
        self.lock().waiting.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn cfg(gap_ms: u64, cooldown_ms: u64) -> GateConfig {
        GateConfig {
            min_gap: Duration::from_millis(gap_ms),
            interactive_gap: Duration::from_millis(gap_ms), // the same gap for everyone: not what these tests are about
            cooldown: Duration::from_millis(cooldown_ms),
            max_cooldown: Duration::ZERO, // never grows: these tests are about the base cooldown
            ..GateConfig::NONE
        }
    }

    #[test]
    fn a_direct_request_takes_no_turn_and_leaves_the_gap_of_yt_dlp_alone() {
        let g = Gate::new(cfg(300, 0));
        let started = Instant::now();
        assert_eq!(g.run("a", || Ok(1)), Ok(1));
        // Several direct requests at once while the quiet gap after the run is still on: none of them waits.
        let t = Instant::now();
        for _ in 0..5 {
            assert_eq!(g.direct("d", || Ok(2)), Ok(2));
        }
        assert!(
            t.elapsed() < Duration::from_millis(150),
            "{:?}",
            t.elapsed()
        );
        // The next yt-dlp run still waits out the gap that began when the last one ended.
        assert_eq!(g.run("b", || Ok(3)), Ok(3));
        assert!(started.elapsed() >= Duration::from_millis(300));
    }

    #[test]
    fn a_rate_limit_answered_to_a_direct_request_holds_back_direct_requests_and_leaves_yt_dlp_its_turn()
     {
        let g = Gate::new(cfg(0, 60_000));
        assert_eq!(
            g.direct("d", || Err::<u8, _>(SourceError::RateLimited)),
            Err(SourceError::RateLimited)
        );
        let ran = AtomicUsize::new(0);
        let count = || {
            ran.fetch_add(1, Ordering::SeqCst);
            Ok(1u8)
        };
        assert_eq!(g.direct("d", count), Err(SourceError::RateLimited));
        assert_eq!(ran.load(Ordering::SeqCst), 0, "no direct request was made");
        // yt-dlp is the next option: it still gets its turn.
        assert_eq!(g.run("r", count), Ok(1));
        assert_eq!(ran.load(Ordering::SeqCst), 1);
        // Once yt-dlp is limited as well, everything waits.
        assert_eq!(
            g.run("r", || Err::<u8, _>(SourceError::RateLimited)),
            Err(SourceError::RateLimited)
        );
        assert_eq!(g.run("r", count), Err(SourceError::RateLimited));
        assert_eq!(ran.load(Ordering::SeqCst), 1, "nothing more was started");
    }

    fn with_budget(budget: u32) -> GateConfig {
        GateConfig {
            hourly_budget: budget,
            ..cfg(0, 0)
        }
    }

    #[test]
    fn background_player_requests_stop_at_the_budget_and_the_listeners_do_not() {
        let g = Gate::new(with_budget(4));
        // Two songs' worth (two requests each) use the whole budget.
        for _ in 0..2 {
            assert_eq!(background(|| g.player("p", 2, || Ok(1))), Ok(1));
        }
        let ran = AtomicUsize::new(0);
        let count = || {
            ran.fetch_add(1, Ordering::SeqCst);
            Ok(1u8)
        };
        assert_eq!(
            background(|| g.player("p", 2, count)),
            Err(SourceError::RateLimited)
        );
        assert_eq!(ran.load(Ordering::SeqCst), 0, "nothing was started");
        // What is waited for goes on, and the refusal started no cooldown.
        assert_eq!(g.player("p", 2, count), Ok(1));
        assert_eq!(g.direct("d", count), Ok(1));
        assert_eq!(ran.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn yt_dlp_runs_and_player_requests_share_one_budget() {
        let g = Gate::new(with_budget(3));
        assert_eq!(g.player("p", 2, || Ok(1)), Ok(1));
        assert_eq!(background(|| g.run("r", || Ok(2))), Ok(2));
        // The run was the third: the budget is used, for either kind of background request.
        assert_eq!(
            background(|| g.player("p", 1, || Ok(3))),
            Err(SourceError::RateLimited)
        );
        assert_eq!(
            background(|| g.run("r", || Ok(4))),
            Err(SourceError::RateLimited)
        );
    }

    #[test]
    fn a_pair_cannot_overrun_one_remaining_slot() {
        let gate = Gate::new(with_budget(3));
        assert!(background(|| gate.player("resolve", 2, || Ok(()))).is_ok());
        assert_eq!(
            background(|| gate.player("resolve", 2, || Ok(()))),
            Err(SourceError::RateLimited)
        );
        assert!(gate.status().contains("2 player requests · 1 refused"));
        gate.retry_after(3600);
        assert!(gate.lock().cooling(Instant::now()).unwrap() >= Duration::from_secs(3599));
    }

    #[test]
    fn without_a_budget_player_requests_are_never_refused() {
        let g = Gate::new(with_budget(0));
        for _ in 0..50 {
            assert_eq!(background(|| g.player("p", 2, || Ok(1))), Ok(1));
        }
    }

    // ---- the pacing rules, with made-up clocks: no sleeping ---------------------------------

    #[test]
    fn a_rate_limit_starts_a_cooldown_that_ends_on_time() {
        let t0 = Instant::now();
        let c = cfg(1_000, 120_000);
        let mut st = State::default();
        assert_eq!(st.cooling(t0), None);
        st.finished(t0, c, Outcome::RateLimited);
        assert_eq!(
            st.cooling(t0 + Duration::from_secs(30)),
            Some(Duration::from_secs(90))
        );
        assert_eq!(st.cooling(t0 + Duration::from_mins(2)), None);
        assert_eq!(st.cooling(t0 + Duration::from_secs(500)), None);
    }

    #[test]
    fn an_ordinary_run_leaves_only_the_short_gap() {
        let t0 = Instant::now();
        let mut st = State::default();
        st.finished(t0, cfg(1_000, 120_000), Outcome::Succeeded);
        assert_eq!(st.cooling(t0), None, "no cooldown without a rate limit");
        let gap = Duration::from_secs(1);
        assert_eq!(st.pause(t0, gap), Duration::from_secs(1));
        assert_eq!(
            st.pause(t0 + Duration::from_millis(400), gap),
            Duration::from_millis(600)
        );
        assert_eq!(st.pause(t0 + Duration::from_secs(5), gap), Duration::ZERO);
    }

    #[test]
    fn what_the_listener_waits_for_starts_after_a_shorter_gap() {
        let t0 = Instant::now();
        let c = GateConfig::DEFAULT;
        let mut st = State::default();
        st.finished(t0, c, Outcome::Succeeded);
        let quick = st.gap_for(t0, c, Priority::Interactive);
        let slow = st.gap_for(t0, c, Priority::Background);
        assert_eq!(quick, Duration::from_millis(250));
        assert_eq!(slow, Duration::from_secs(1));
        assert_eq!(st.pause(t0, quick), Duration::from_millis(250));
        assert_eq!(st.pause(t0, slow), Duration::from_secs(1));
        // an interactive gap set above the general one is capped by it
        let odd = GateConfig {
            interactive_gap: Duration::from_secs(5),
            ..c
        };
        assert_eq!(
            st.gap_for(t0, odd, Priority::Interactive),
            Duration::from_secs(1)
        );
    }

    fn budget(n: u32) -> GateConfig {
        GateConfig {
            min_gap: Duration::from_secs(1),
            interactive_gap: Duration::from_millis(250),
            hourly_budget: n,
            budget_window: Duration::from_hours(1),
            cooldown: Duration::from_mins(2),
            max_cooldown: Duration::from_mins(30),
        }
    }

    #[test]
    fn background_runs_are_paced_to_the_hourly_rate_once_half_the_budget_is_used() {
        let t0 = Instant::now();
        let c = budget(100);
        let mut st = State::default();
        for i in 0..49 {
            st.record_start(t0 + Duration::from_secs(i), c);
        }
        let now = t0 + Duration::from_mins(1);
        assert_eq!(
            st.gap_for(now, c, Priority::Background),
            Duration::from_secs(1)
        );
        st.record_start(now, c); // the 50th: half the budget
        assert_eq!(
            st.gap_for(now, c, Priority::Background),
            Duration::from_secs(36)
        );
        // the listener's own requests keep the short gap
        assert_eq!(
            st.gap_for(now, c, Priority::Interactive),
            Duration::from_millis(250)
        );
    }

    #[test]
    fn background_runs_are_refused_when_the_budget_is_used_but_the_listeners_are_not() {
        let t0 = Instant::now();
        let c = budget(3);
        let mut st = State::default();
        for i in 0..3 {
            st.record_start(t0 + Duration::from_secs(i), c);
        }
        let now = t0 + Duration::from_secs(10);
        assert!(st.over_budget(now, c, Priority::Background));
        assert!(!st.over_budget(now, c, Priority::Interactive));
        // an interactive run still counts
        st.record_start(now, c);
        assert_eq!(st.used(now, c), 4);
        // the hour rolls: the oldest runs leave and background work has room again
        let later = t0 + Duration::from_secs(3_600 + 1);
        assert_eq!(st.used(later, c), 2);
        assert!(!st.over_budget(later, c, Priority::Background));
    }

    #[test]
    fn no_budget_means_nothing_is_counted_or_refused() {
        let t0 = Instant::now();
        let mut st = State::default();
        for i in 0..1_000 {
            st.record_start(t0 + Duration::from_secs(i), GateConfig::NONE);
        }
        assert!(st.started.is_empty(), "nothing to grow without a budget");
        assert!(!st.over_budget(t0, GateConfig::NONE, Priority::Background));
    }

    #[test]
    fn a_zero_cooldown_means_no_cooldown() {
        let t0 = Instant::now();
        let mut st = State::default();
        st.finished(t0, GateConfig::NONE, Outcome::RateLimited);
        assert_eq!(st.cooling(t0), None);
    }

    #[test]
    fn escalation_doubles_up_to_the_cap_and_never_goes_below_the_base() {
        let (base, max) = (Duration::from_mins(2), Duration::from_mins(30));
        let steps: Vec<u64> = (0..7).map(|n| escalate(base, max, n).as_secs()).collect();
        assert_eq!(steps, [120, 240, 480, 960, 1_800, 1_800, 1_800]);
        assert_eq!(escalate(base, max, u32::MAX), max, "no overflow");
        assert_eq!(
            escalate(base, Duration::ZERO, 5),
            base,
            "a cap below the base means no growth"
        );
    }

    #[test]
    fn one_or_two_refused_requests_start_no_cooldown_but_three_in_a_row_do() {
        let t0 = Instant::now();
        let c = cfg(0, 120_000);
        let mut st = State::default();
        for _ in 0..(FORBIDDEN_LIMIT - 1) {
            assert_eq!(st.finished(t0, c, Outcome::Forbidden), None);
            assert_eq!(
                st.cooling(t0),
                None,
                "one song's 403 must not lock everything out"
            );
        }
        assert_eq!(
            st.finished(t0, c, Outcome::Forbidden),
            Some(Duration::from_mins(2)),
            "the third in a row is treated like a rate limit"
        );
        assert!(st.cooling_runs(t0).is_some());
    }

    #[test]
    fn three_refused_yt_dlp_runs_hold_back_yt_dlp_but_not_direct_requests() {
        let gate = Gate::new(cfg(0, 60_000));
        for _ in 0..FORBIDDEN_LIMIT {
            let _ = gate.run("t", || Err::<(), _>(SourceError::Forbidden));
        }
        assert_eq!(
            gate.run("t", || -> Result<(), SourceError> {
                panic!("must not run")
            }),
            Err(SourceError::RateLimited)
        );
        assert_eq!(
            gate.direct("search", || Ok(1)),
            Ok(1),
            "other clients are still asked"
        );
        assert!(
            gate.status().contains("yt-dlp is tried again"),
            "{}",
            gate.status()
        );
    }

    #[test]
    fn the_status_says_what_a_rate_limit_holds_back() {
        let gate = Gate::new(cfg(0, 60_000));
        assert!(!gate.status().contains("resume"));
        let _ = gate.direct("search", || Err::<(), _>(SourceError::RateLimited));
        let line = gate.status();
        assert!(
            line.contains("Searches and new songs resume in 1 min"),
            "{line}"
        );
        assert!(!line.contains("Background work"), "{line}");
        let gate = Gate::new(cfg(0, 60_000));
        gate.pause_background(Duration::from_secs(90));
        assert!(
            gate.status().contains("Background work resumes in 2 min"),
            "{}",
            gate.status()
        );
    }

    #[test]
    fn a_success_or_a_different_failure_keeps_the_count_honest() {
        let t0 = Instant::now();
        let c = cfg(0, 120_000);
        let mut st = State::default();
        st.finished(t0, c, Outcome::Forbidden);
        st.finished(t0, c, Outcome::Forbidden);
        // A success in between: the next refusal is the first of a new run.
        st.finished(t0, c, Outcome::Succeeded);
        assert_eq!(st.finished(t0, c, Outcome::Forbidden), None);
        assert_eq!(st.finished(t0, c, Outcome::Forbidden), None);
        // An unrelated failure (offline, unavailable song) says nothing: it neither counts nor resets.
        st.finished(t0, c, Outcome::Failed);
        assert!(st.finished(t0, c, Outcome::Forbidden).is_some());
    }

    #[test]
    fn a_run_that_returns_forbidden_is_counted_by_the_gate() {
        let gate = Gate::new(cfg(0, 60_000));
        for _ in 0..2 {
            assert_eq!(
                gate.run("t", || Err::<(), _>(SourceError::Forbidden)),
                Err(SourceError::Forbidden)
            );
        }
        // Still allowed to run: two refusals are not a block.
        assert_eq!(gate.run("t", || Ok(1)), Ok(1));
        for _ in 0..3 {
            let _ = gate.run("t", || Err::<(), _>(SourceError::Forbidden));
        }
        // Now it is cooling down and refuses without calling the closure.
        assert_eq!(
            gate.run("t", || -> Result<(), SourceError> {
                panic!("must not run")
            }),
            Err(SourceError::RateLimited)
        );
    }

    #[test]
    fn rate_limits_in_a_row_lengthen_the_cooldown() {
        let t0 = Instant::now();
        let c = GateConfig {
            max_cooldown: Duration::from_mins(8),
            ..cfg(0, 120_000)
        };
        let mut st = State::default();
        let mut pauses = Vec::new();
        for _ in 0..5 {
            pauses.push(st.finished(t0, c, Outcome::RateLimited).unwrap().as_secs());
        }
        assert_eq!(pauses, [120, 240, 480, 480, 480]);
        assert_eq!(st.cooling(t0), Some(Duration::from_mins(8)));
    }

    #[test]
    fn a_successful_run_starts_the_cooldown_over_but_other_errors_do_not() {
        let t0 = Instant::now();
        let c = GateConfig {
            max_cooldown: Duration::from_mins(30),
            ..cfg(0, 120_000)
        };
        let mut st = State::default();
        st.finished(t0, c, Outcome::RateLimited);
        st.finished(t0, c, Outcome::RateLimited);
        assert_eq!(st.strikes, 2);
        assert_eq!(st.finished(t0, c, Outcome::Failed), None);
        assert_eq!(st.strikes, 2, "being offline says nothing about the limit");
        assert_eq!(st.finished(t0, c, Outcome::Succeeded), None);
        assert_eq!(st.strikes, 0);
        let again = st.finished(t0, c, Outcome::RateLimited);
        assert_eq!(again, Some(Duration::from_mins(2)));
    }

    #[test]
    fn the_gate_itself_lengthens_the_cooldown_after_a_second_rate_limit() {
        let gate = Gate::new(GateConfig {
            max_cooldown: Duration::from_millis(400),
            ..cfg(0, 50)
        });
        let limited = || gate.run::<()>("x", || Err(SourceError::RateLimited));
        assert_eq!(limited(), Err(SourceError::RateLimited));
        assert_eq!(gate.lock().strikes, 1);
        thread::sleep(Duration::from_millis(70)); // the first cooldown (50 ms) is over
        assert_eq!(limited(), Err(SourceError::RateLimited)); // a real run, limited again
        assert_eq!(gate.lock().strikes, 2);
        thread::sleep(Duration::from_millis(70)); // 70 ms is not enough any more: the cooldown is 100 ms
        assert_eq!(
            gate.run("late", || Ok(())),
            Err(SourceError::RateLimited),
            "refused without running"
        );
        assert_eq!(gate.lock().strikes, 2, "a refusal is not another strike");
        thread::sleep(Duration::from_millis(60));
        assert_eq!(gate.run("recovered", || Ok(1)), Ok(1));
        assert_eq!(gate.lock().strikes, 0);
    }

    #[test]
    fn the_newest_waiter_gets_the_slot_first_and_the_slot_frees_when_nobody_waits() {
        let mut st = State {
            busy: true,
            waiting: vec![
                (4, Priority::Interactive),
                (7, Priority::Interactive),
                (9, Priority::Interactive),
            ],
            ..State::default()
        };
        assert!(st.pass_on());
        assert_eq!(st.granted, Some(9));
        assert!(st.busy, "the slot is handed over, never freed in between");
        st.granted = None;
        assert!(st.pass_on() && st.pass_on());
        assert_eq!(st.waiting, Vec::<(u64, Priority)>::new());
        assert!(!st.pass_on());
        assert!(!st.busy);
    }

    #[test]
    fn interactive_waiters_go_before_background_ones_even_when_the_background_one_is_newer() {
        let mut st = State {
            busy: true,
            waiting: vec![
                (1, Priority::Background),
                (2, Priority::Interactive),
                (3, Priority::Background),
                (4, Priority::Background),
            ],
            ..State::default()
        };
        assert!(st.pass_on());
        assert_eq!(st.granted, Some(2), "the person's own request first");
        st.granted = None;
        assert!(st.pass_on());
        assert_eq!(
            st.granted,
            Some(4),
            "then background work, newest first as before"
        );
        st.granted = None;
        assert!(st.pass_on() && st.pass_on());
        assert_eq!(st.waiting, [] as [(u64, Priority); 0]);
    }

    #[test]
    fn background_marks_only_the_closure_and_restores_the_previous_priority() {
        assert_eq!(current_priority(), Priority::Interactive);
        background(|| {
            assert_eq!(current_priority(), Priority::Background);
            background(|| assert_eq!(current_priority(), Priority::Background));
            assert_eq!(current_priority(), Priority::Background);
        });
        assert_eq!(current_priority(), Priority::Interactive);
    }

    // ---- the gate itself, with real threads and no pacing -----------------------------------

    #[test]
    fn a_waiting_caller_that_is_no_longer_wanted_leaves_without_running() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        let gate = Arc::new(Gate::new(GateConfig::NONE));
        let stale = Arc::new(AtomicBool::new(false));
        let ran = Arc::new(AtomicBool::new(false));
        let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let holder = {
            let gate = Arc::clone(&gate);
            thread::spawn(move || {
                let _ = gate.run("holder", || {
                    started_tx.send(()).unwrap();
                    go_rx.recv().unwrap();
                    Ok(())
                });
            })
        };
        started_rx.recv().unwrap();
        let waiter = {
            let (gate, stale, ran) = (Arc::clone(&gate), Arc::clone(&stale), Arc::clone(&ran));
            thread::spawn(move || {
                abandon_when(
                    move || stale.load(Ordering::SeqCst),
                    || {
                        gate.run("waiter", || {
                            ran.store(true, Ordering::SeqCst);
                            Ok(())
                        })
                    },
                )
            })
        };
        while gate.queued() == 0 {
            thread::sleep(Duration::from_millis(5));
        }
        stale.store(true, Ordering::SeqCst);
        let result = waiter.join().unwrap();
        assert!(result.is_err());
        assert!(!ran.load(Ordering::SeqCst), "it never ran yt-dlp");
        assert_eq!(gate.queued(), 0, "and it left the line");
        go_tx.send(()).unwrap();
        holder.join().unwrap();
    }

    #[test]
    fn runs_never_overlap() {
        let gate = Arc::new(Gate::new(GateConfig::NONE));
        let (now, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let (gate, now, peak) = (gate.clone(), now.clone(), peak.clone());
                thread::spawn(move || {
                    gate.run("test", || {
                        let n = now.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(n, Ordering::SeqCst);
                        thread::sleep(Duration::from_millis(5));
                        now.fetch_sub(1, Ordering::SeqCst);
                        Ok(())
                    })
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap().unwrap();
        }
        assert_eq!(peak.load(Ordering::SeqCst), 1, "two yt-dlp runs overlapped");
    }

    #[test]
    fn while_a_run_is_busy_the_latest_request_is_served_first() {
        let gate = Arc::new(Gate::new(GateConfig::NONE));
        let order = Arc::new(Mutex::new(Vec::new()));
        let (hold_tx, hold_rx) = std::sync::mpsc::channel::<()>();
        let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
        let first = {
            let gate = gate.clone();
            thread::spawn(move || {
                gate.run("first", || {
                    started_tx.send(()).unwrap();
                    hold_rx.recv().unwrap(); // hold the slot until told
                    Ok(())
                })
            })
        };
        started_rx.recv().unwrap();
        let mut waiters = Vec::new();
        for n in 1..=3 {
            let (gate2, order) = (gate.clone(), order.clone());
            waiters.push(thread::spawn(move || {
                gate2.run("later", || {
                    order.lock().unwrap().push(n);
                    Ok(())
                })
            }));
            while gate.queued() < n {
                thread::yield_now(); // be sure this one is in line before the next arrives
            }
        }
        hold_tx.send(()).unwrap();
        first.join().unwrap().unwrap();
        for w in waiters {
            w.join().unwrap().unwrap();
        }
        assert_eq!(*order.lock().unwrap(), vec![3, 2, 1]);
    }

    #[test]
    fn a_rate_limit_refuses_the_rest_of_the_line_without_running_them() {
        let gate = Arc::new(Gate::new(cfg(0, 60_000)));
        let ran = Arc::new(AtomicUsize::new(0));
        let (hold_tx, hold_rx) = std::sync::mpsc::channel::<()>();
        let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
        let limited = {
            let (gate, ran) = (gate.clone(), ran.clone());
            thread::spawn(move || {
                gate.run("limited", || {
                    ran.fetch_add(1, Ordering::SeqCst);
                    started_tx.send(()).unwrap();
                    hold_rx.recv().unwrap();
                    Err::<(), _>(SourceError::RateLimited)
                })
            })
        };
        started_rx.recv().unwrap();
        let queued: Vec<_> = (1..=3)
            .map(|n| {
                let (gate2, ran) = (gate.clone(), ran.clone());
                let h = thread::spawn(move || {
                    gate2.run("queued", || {
                        ran.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    })
                });
                while gate.queued() < n {
                    thread::yield_now();
                }
                h
            })
            .collect();
        hold_tx.send(()).unwrap();
        assert_eq!(limited.join().unwrap(), Err(SourceError::RateLimited));
        for h in queued {
            assert_eq!(h.join().unwrap(), Err(SourceError::RateLimited));
        }
        assert_eq!(
            ran.load(Ordering::SeqCst),
            1,
            "only the limited run touched the server"
        );
        // And a caller arriving later is refused immediately too.
        assert_eq!(gate.run("late", || Ok(())), Err(SourceError::RateLimited));
    }

    #[test]
    fn the_quiet_gap_is_kept_between_runs() {
        let gate = Gate::new(cfg(80, 0));
        gate.run("a", || Ok(())).unwrap();
        let t = Instant::now();
        gate.run("b", || Ok(())).unwrap();
        assert!(
            t.elapsed() >= Duration::from_millis(80),
            "{:?}",
            t.elapsed()
        );
    }

    #[test]
    fn a_panicking_run_does_not_wedge_the_gate() {
        let gate = Arc::new(Gate::new(GateConfig::NONE));
        let g = gate.clone();
        let r = thread::spawn(move || g.run::<()>("boom", || panic!("tool blew up"))).join();
        assert!(r.is_err());
        assert_eq!(gate.run("after", || Ok(5)), Ok(5));
    }
}
