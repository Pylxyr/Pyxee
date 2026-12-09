# Milestone 4: real engine, sources, search, queue

## What changed
- `crates/sources`: `MusicSource` (search, resolve_stream, related, suggest, supported_filters) with a YouTube
  implementation (YouTube's own endpoints first; yt-dlp, when it is installed, for the rest), a local-files implementation and a router by key prefix (`yt:` / `file:`). yt-dlp runs through one
  wrapper with a timeout, parallel pipe draining, and error classification (offline, rate limited, unavailable,
  tool missing). yt-dlp is optional and not bundled. Songs, Videos, Artists, Playlists and All are searched on YouTube
  Music directly (`ytmusic::fetch_songs` and `fetch_search`); yt-dlp is only the fallback when that does not answer. The
  Videos, Artists, Playlists and All requests follow the website's own request and answer as `ytmusicapi` documents them
  and are tested against recorded-shape fixtures only, not yet against live YouTube (a tab that lists nothing is asked
  again without a filter, so a changed tab value still finds its rows). Without a yt-dlp, a search YouTube Music cannot
  answer says so. Whether a yt-dlp may be run at all is `ToolSwitch` (Settings > Updates > Use yt-dlp, `pyxee.useYtdlp`,
  off by default, pushed with `set_ytdlp`): off, no yt-dlp is started, whatever is installed (`tool_available`, and a check
  in `run`), and a call that needs one says it is turned off.
- `crates/audio`: `Pipeline` (producer thread -> small buffer -> device `Consumer`) with instant flush, pause, heard
  position, and the `HeardTracker` fed from real consumption; in-place seek; typed track failures; `output` (cpal/WASAPI).
- `crates/app/src/engine.rs`: turns the player's effects into resolve -> open -> prefetch -> play and the pipeline's reports
  into engine events. No thread of its own: driven by `handle(effect)` and `poll()`, so it is tested step by step.
  `runner.rs` runs it on a thread, or a stand-in that fails honestly when no audio device exists, or the simulator
  (`PYXEE_SIM=1`) for UI work.
- UI: search (live suggestions, filters, loading/empty/error states with retry), row menus, and the queue screen
  (drag to reorder, move up/down buttons, remove and clear with Undo).

## How playback works now
1. `StartTrack` flushes the pipeline, resolves the stream (URLs cached 15 minutes), opens it and queues it.
   libav (a minimal static FFmpeg linked into the app; no ffmpeg process) is the only decoder. The stream address comes
   from YouTube's own `player` endpoint first (`innertube.rs`: one request in this process, which needs no JavaScript
   runtime and no proof-of-origin token; the address is checked with a one-byte request before it is used) and from
   yt-dlp when that gives nothing (any failure except a rate limit or being offline). Which client the request is made
   as is a table of 18 (`innertube::CLIENTS`). The ladder is the five that opened streams in the probe, in this
   order: `VISIONOS`, `VISIONOS_0_1` (both opened every song tried, once the request was made as a visitor), then three
   Android VR versions (they opened only a very popular song). The client that worked last is asked first, at most three
   are asked per song, and one that was refused rests for 30 minutes. The others are probe-only: the probe saw HTTP 400
   (`IOS`, `IPADOS`, `ANDROID_CREATOR`), answers with no audio addresses (`ANDROID`), or a demand to sign in or to reload
   the page (the music, web and TV clients). Requests go out as a visitor: the id YouTube gives every browser
   (`music.youtube.com/sw.js_data`, else YouTube's `visitor_id` page, else the one named in YouTube's own first answer;
   kept six hours) is in the request's context and in `X-Goog-Visitor-Id`. Without it YouTube asked every client but one
   for a very popular song to prove it is not a bot. If it still answers "Sign in to confirm you're not a bot" the
   ladder stops (every client is told the same), the visitor id is replaced once and the client asked again, and then
   yt-dlp takes over. A format that is only the short preview of a long song (`approxDurationMs` of at most 90 s and
   below nine tenths of the song) is never picked. The answer's `loudnessDb` is kept in the stream's metadata; when the
   client that gave the stream states none (`VISIONOS` does not), the `ANDROID` client is asked for it, one more request.
   `PYXEE_STREAM_CLIENTS` narrows the ladder (`VISIONOS,IOS`). To see which clients answer on a given network, run
   `cargo run --release -p pyxee-spike --bin probeclients` and read `target/probe-report.md` (see `development.md`).
   `PYXEE_DIRECT_STREAMS=0` (developer builds) leaves it to yt-dlp alone. Both ask for Opus in WebM first and AAC-LC in
   M4A second; a stream it cannot read fails with the format named in the log and the song is skipped (see "In-process
   libav" below). The player request takes no turn in the gate (below), so songs open at the speed of the network; a cooldown still refuses it. Autoplay works the same way: the songs that follow a song are asked of YouTube Music's own `next` endpoint (its radio) first and of yt-dlp's mix when that fails or lists nothing (`PYXEE_YTMUSIC_DIRECT=0` leaves it to yt-dlp).
2. While a track plays, the next one is resolved, opened and decoded ahead; the pipeline joins them with no gap.
3. "Now playing" changes only when the device has consumed the audio (see docs/core.md).
4. A stream URL that is rejected mid-song (403/410) makes the track stop producing audio; when the listener reaches that
   point the engine reports `UrlExpired` at the exact frame it died, the player re-resolves, and playback resumes there.
5. Seek jumps inside the open source of the current track (`Pipeline::seek_in_place`): nothing is resolved or downloaded again
   and the queued next track stays queued. Only when that is not possible (the source cannot seek in place, the track is no
   longer the one in the pipeline, or the producer is waiting on the network for more than 200 ms) the track is re-opened at the
   offset and the pre-decoded next track is re-queued.

6. Volume levelling (on by default; **Settings -> Playback**, **Even out the volume**; `crates/app/src/leveling.rs`).
   Every song is brought to a loudness target: -14 LUFS unless another is chosen (-11, -19, or -23, the EBU R128
   broadcast level). The gain is applied where the samples leave the decoder (`PreparedTrack::set_gain`), so gapless
   joins and crossfades need nothing extra. What is known about a song, best first:
   - Pyxee's own measurement (below): the song is moved to the target, down by at most 20 dB or up by at most 12 dB,
     and up only as far as its true peak stays at or below -1 dBTP.
   - What the source states: `loudnessDb` from `YouTube`'s answer (relative to -14 LUFS; some clients state it and some
     do not, see `docs/development.md`), kept beside a song kept for offline play, or, for a file on this PC, its
     ReplayGain track gain shifted 4 dB (ReplayGain aims for -18 LUFS). Without a peak, this only ever turns down.
   - Nothing: the song plays as it is.

   **Measuring** (`crates/audio/src/analysis.rs`, `crates/app/src/analyzer.rs`): while levelling is on, a file on this PC
   is measured when it is opened, and a stream once all of it has arrived (the whole of a song is downloaded ahead of
   the decoder), on one background thread. Integrated loudness and true peak follow ITU-R BS.1770 / EBU R128 (the
   `ebur128` crate). The same pass records where the sound begins and ends, and the song's shape: 160 equal stretches, each the
   mean loudness of its part in dB below the loudest one (30 dB or more below is 0, the loudest 255). The shape is sent to the window
   once (`song-shape`, `{ id, bins }`, like `stream-quality`) and drawn as the seek line of Now Playing. It is measured whether
   or not levelling is on, because it only needs the one pass. The same pass also reads the tempo and beats, for automix
   (see *Automix* below). Results are kept in the `analysis` cache
   folder, one small file per *source* (a video's WebM and M4A streams are separate; a file is identified by path, size
   and modified time), at most 4000; a result from an older analysis version (`analysis::VERSION`) is measured again. A song measured for the first time while it is heard eases to the new level over
   4 s, unless the source stated a loudness: then it stays at that level for this play. Changing the setting or the
   target is heard within the buffered couple of seconds.

7. Crossfade (off by default; **Settings -> Playback**, 0 to 12 s; `Crossfade` in `crates/audio/src/pipeline.rs`, the mixing in
   `GaplessSource::fill_with`). During the last seconds of a song the queued one starts under it and the two are mixed with an
   equal-power curve (cos / sin, so the loudness stays level). The fade needs the exact end of the song, which a stream only
   gives once the decoder has reached it, so the engine tells each track how long its song is (`PreparedTrack::set_duration_hint`)
   and, from a few seconds before the earliest possible start, the track decodes `fade` seconds ahead of the listener. Rules:
   - It only happens when one song follows another by itself. A skip, a seek and a stop are instant, and a seek or skip
     during a fade ends it.
   - A song of unknown length, a next song that is not queued yet, or a stated length that is more than about 8 s too long
     join gaplessly, as with the setting off. Nothing fails; there is just no fade.
   - A fade is at most a third of the song it ends, and shorter than 50 ms is not done.
   - The window moves on to the next song when the fade begins (`Finished` of the first and `Started` of the second are
     announced at the same frame), so everything that follows what was heard counts the first song up to there.
   - With **Automix** on, a pair of songs that are both measured goes the way automix chooses instead (next section); the
     crossfade length still applies to a pair that is not measured yet.

## Verified here (automated, no network)
Gapless order and zero silence, skip, pause (clock and audio freeze), seek, unplayable track skipped, offline stays on the
track with Retry, radio continues after the queue ends, repeat-one loops seamlessly, and the expired-URL recovery against a
local HTTP server that starts returning 403 mid-song.

## Historical snapshot: what was not verified when this was written
This section is a snapshot from early development, when the sandbox the engine was written in could not reach YouTube or a
sound card. It is not kept up to date and does not say what has been verified since. For live checks on a Windows PC run
`scripts\check-windows.cmd` (see `scripts/check-windows.ps1` for what it checks). As written then, these shapes came from what was known of yt-dlp, not from live output:
- `spike search "lowtide" --filter all|songs|videos|artists|playlists` and `spike related yt:<id>`: do the results parse?
  Does the Songs search URL (see `search_target`) work in your yt-dlp? Does the `list=RD<id>` mix return tracks?
  If yt-dlp needs a JavaScript runtime for YouTube it will say so on stderr.
- The suggestions endpoint (`suggestqueries.google.com`): off by default, so nothing typed in the search box leaves the app before a search is submitted; a developer build can turn it on with `PYXEE_SUGGESTIONS=1`.
- Real WASAPI output: gapless on a real device, device latency compensation, underruns.
- Albums search is not supported yet (needs a dedicated albums API); the filter is shown disabled.
- Instant skip: a skip to the song that was prefetched (`Engine::start_prefetched`, `Pipeline::skip_to_queued`) drops what
  plays and what was decoded ahead and starts that song from its already open stream: nothing is resolved, opened or
  downloaded again. A skip to any other song still opens it, using the cached URL.

## Volume
The slider (0-100) is sent to the engine at start-up and on every change (`set_volume`). The audio callback applies it as a
gain of percent squared (50% is -12 dB, which sounds like "half as loud") and ramps from the previous gain across each buffer,
so changing it never clicks. While nothing is playing the gain simply follows the setting, so a quiet setting never blips loudly
at the start of the next track (this bug was caught by a test). Muting keeps tracks advancing and announced; only the sound stops.

## Output sample format
Decoding and mixing are 32-bit float. When the device takes integers (8 or 16 bit, or packed 24 bit), the output adds
triangular (TPDF) dither of one step before rounding, which keeps the rounding error from following the signal
(Lipshitz, Wannamaker and Vanderkooy, "Quantization and Dither: A Theoretical Survey", J. Audio Eng. Soc. 40, 1992).
A buffer that already sits exactly on the device's steps (a 16-bit file at full volume with nothing applied) is passed
through bit for bit (`Dither` in `crates/audio/src/output.rs`). A FLAC file that states its length reports it from the
decoder (`px_duration_ms`), so a file without tags can still crossfade.

## SponsorBlock
Off by default (**Settings -> Playback**; `ShellSettings::sponsorblock` in `shell.json`: on/off, categories, optional server). For a
`yt:` song the app asks the SponsorBlock server for its marked ranges by hash prefix (`pyxee_sources::sponsorblock`: the first 4 hex
digits of the video id's SHA-256, the chosen categories, the `skip` action only; the answer is filtered to the exact video, to
the categories asked for, and to ranges timed on a video as long as the song, then sorted and merged). The lookup runs on its own
thread when the song is started or prefetched (`SponsorBlock::want`, in `crates/app/src/sponsor.rs`), is kept for the last 96
songs; a failed lookup is tried again after a minute (the engine asks on every poll, so the playing song is looked up again
by itself), and a rate-limit answer holds back the lookups of every song for a minute; a change of settings drops what was found. The engine checks the heard
position on every poll (100 ms mid-song) and steps over a range with an in-place seek (`Skipper`): once per range, 120 ms before
it would be heard, not again after a seek by the listener (a seek into a range plays it through; nothing is stepped over for
1.5 s after any seek), and to the next song when the range runs to within 0.5 s of the end. Songs from the PC are never looked up.

## Equalizer
Ten peaking filters (one octave wide, centres 31 Hz to 16 kHz, RBJ cookbook biquads in `f64`) plus a preamp, in
`crates/audio/src/eq.rs`. Off by default; **Settings -> Playback**. The settings (on/off, preamp, ten gains, in tenths of a dB,
within 12 dB either way) are kept in `shell.json` (`ShellSettings::eq`) and reach the audio callback through `EqControl`, a
handle of atomics with a version number (`eq_set`); nothing on the hot path takes a lock. A dragged slider sends every step to the
engine with `save: false` and the file is written once, when it is let go.

- **Where it runs:** in the device callback (`Consumer::pull`), after the buffer and before the volume, not in the producer
  thread. The producer decodes about 2 s ahead, so a change made there would be heard after up to 2 s; here it is heard from
  the next buffer. Seeks, skips and flushes reset the filters (`Equalizer::reset`) so the tail of the old audio does not ring
  into the new, and the equalizer fades in over that buffer.
- **No clipping:** the summed response of the bands is measured (every 1/24 octave and at each centre) and the preamp takes
  its peak off again, so raising bands turns the whole sound down a little instead of distorting. Cuts need nothing. What
  the headroom cannot catch (a preamp above 0 dB, a hot master) passes a soft limiter that leaves everything below 0.95 alone
  and never reaches 1.0.
- **Costs nothing when unused:** off, or on but flat (no band moved, preamp 0), `process` is one atomic load. Bands at 0 dB and
  bands above 45% of the sample rate are skipped. Switching on or off, or going flat, fades over one buffer, like the preamp.
- A NaN or infinity in the stream is replaced by silence before it can reach a filter's state.

## Tempo and pitch
Faster or slower without changing the pitch, and higher or lower without changing the speed: `crates/audio/src/tune.rs`, which
wraps Signalsmith Stretch (MIT, a phase vocoder; the `ssstretch` crate compiles its C++ header into the app). **Settings ->
Playback**: speed from 0.5x to 2x on a logarithmic slider (one-tap 0.75x, 0.9x, 1x, 1.1x, 1.25x, 1.5x) and pitch up to 12
semitones either way in steps of 0.1. The settings (`ShellSettings::tune`, tempo in thousandths of normal speed and pitch in
cents) are kept in `shell.json` and reach the callback through `TuneControl`, atomics with a version number (`tune_set`), like
the equalizer's.

- **Where it runs:** the last stage of the device callback before the equalizer (`Consumer::pull` -> `Tuner::fill`), so a
  change is heard from the next buffer, not after the 2 s that are decoded. At speed `r` a callback of `n` frames uses `n*r`
  frames of the buffer; a fractional carry keeps the average exact.
- **Song time stays song time:** `Filled::taken` is how much of the buffer went by, and that is what `consumed` and the heard
  tracker count. So the position, the lyrics, the heard events and the scrobbles never see the speed. What the stretcher still
  holds (its window, `lag_frames`: the input latency plus the output latency times the speed, 6480 frames at 1.25x and 48 kHz)
  and the device latency, converted to song time, are subtracted as "not heard yet".
- **Normal is not in the way:** with tempo 1x and pitch 0 the samples are copied as they are (a test compares the bits). A stage
  that is running stays in until the song changes or is sought (`reset`), because a vocoder set to "no change" still holds
  audio and dropping it would cut a bit of the song.
- **Starting without a gap:** the stretcher answers with a delay, so a start feeds it the first `lag_frames` of the audio that
  is about to play and throws its output away; from then on what it says is the audio that follows. That works at the start of
  a song, in the middle of one and after a stall, and uses the buffer's look-ahead, so nothing is repeated or missing. The
  first 5 ms fade from the untouched audio, because the first output is not at full level yet. (Signalsmith's own `seek`
  pre-roll was tried first and left a one-sample spike at the first output.)
- **The end is played:** when the buffer runs dry with audio still inside, the stretcher is given one input latency of silence,
  then flushed, and that tail (about 0.1 s) is played and faded over 8 ms. Without it the last words of a song, or the moment
  before a stalled stream, were cut off. After the tail the stage restarts as above when audio comes back.
- **No allocation in the callback:** the stretcher's buffers and the scratch buffers are made when the pipeline is. (Signalsmith's
  `process` only resizes in `configure`, which is read in its header; it was not checked with an allocator.) Changing the pitch
  calls `setTransposeSemitones` in the callback, which assigns a `std::function` and may allocate once per change.
- **Overshoot:** a vocoder can go past full scale a little; the output passes the equalizer's soft limiter (unchanged below 0.95).

Measured (`crates/audio/examples/tune_render.rs`, a 440 Hz tone with a click every half second, 48 kHz; it writes WAV files to
listen to): the song goes by at 1.0000x of the wanted speed from 0.5x to 2x (to four places), the tone is where it should be
(440.00 Hz at every tempo; +3 semitones 524.5 Hz against 523.25, -7 semitones 293.5 against 293.66, +2 semitones at 1.25x 494.5
against 493.88), the level moves by under 0.3 dB, no stretch of near silence longer than 0.2 ms inside the sound (the harness first found 21 ms
at the start at 0.5x: the warm-up was fed at the wrong speed; fixed, with a test), and the sound lags the song by what `lag_frames` says to within 5 frames (clicks
measured; `the_song_runs_ahead_of_the_sound_by_the_reported_lag`). The tests also cover: switching on mid-song without a gap or a
repeat, a click in the first 5 ms of a song, the last 20 ms of a song, a stream that runs dry and comes back, callbacks of 1 frame
to 100000 frames and of odd lengths, extreme settings, and, through the whole pipeline, that the position and `Ended` events follow
song time at 1.25x. **Not checked:** how it sounds on music (a phase vocoder smears drums a little at the extremes; Signalsmith
recommends staying within about 0.75x to 1.5x for the cleanest result) and on a real device.

## Automix
Off by default; **Settings -> Playback**, **Automix** (`Crossfade::set_automix`, the `set_automix` command, `pyxee.automix` in
the window's settings). For each pair of songs that are both measured, `automix::plan` (`crates/audio/src/automix.rs`)
chooses one of three, and `GaplessSource::fill_auto` carries it out:

- **Gapless:** the first song ends at full level and the next starts at full level, each with at most 300 ms of silence at
  that edge (an album that runs on, a live recording), or either song is shorter than 20 s. Joined sample to sample.
- **Beat-matched mix:** both songs have a clear beat (confidence at least 0.3), their beats each lie within 25 ms (RMS) of a
  straight line, and their tempos are within 8% (or one is within 8% of half or double the other). The overlap is 32, 16 or 8
  beats, the most that fits in the longer of the first song's outro and the second's intro (from the cue points above) and
  in a third of either song; the second song's lead-in before its first beat (up to 16 s) is added to it. It ends on the
  first song's last beat, and the second song's first beat lands on a beat of the first. The second song always plays at
  its own speed: over the 8 beats before the overlap, the end of the first song moves to the second one's tempo (a raised
  cosine on its speed) through a time stretcher of its own (Signalsmith Stretch, as in *Tempo and pitch*, with an exact
  speed: a step of a thousandth would drift by about 15 ms over 32 beats), so its pitch does not change.
- **Outro mix:** otherwise. The overlap is the longer of the outro and the intro, within 3 to 12 s and a third of either
  song, and ends where the first song's sound ends.

The second song starts where its sound begins. In the overlap the frequencies above 180 Hz cross with equal power; those
below stay with the first song until 45% of the way and pass to the second by 55% (a bass swap), with gains that add up to
one in a beat-matched mix (the kicks are in step) and with equal power in an outro mix. The split is a 4th-order
Linkwitz-Riley crossover. Its two bands add up to an all-pass, so a stream is split from its first sample whenever automix is on (or not at
all) and keeps that across gapless joins: switching between the plain and the split signal at the edge of a mix would make
the phase of the bass jump (measured: about 70 degrees at 60 Hz). A lookahead limiter (5 ms; a minimum hold followed by a
moving average of the same length, so the gain is down before a peak arrives; 100 ms release) keeps the sum at or under
0.98. It adds no delay: the mix is worked out 5 ms ahead of what is handed out, and after the overlap the limiter goes on
with the second song alone until it has let go (at most 4 s) and then hands back what it holds unchanged.

**Positions stay in song time.** While the first song is bent, the source sends `Event::Timing` (output frame, song frame,
speed) for every block of up to 1024 frames; the heard tracker (`HeardTracker::track_timing`) turns output frames into song
frames from those, so the position, the lyrics, the heard events and the scrobbles never see the bend. The second song,
started past its leading silence, gets one such event too. A song whose mix is called off (the next song was dequeued)
goes back to its own speed over 4 s and plays on; a seek or skip drops the bend. A mix point that a seek went past is
left to the crossfade setting.

**Tempo and beats** (`analysis.rs`, in the measuring pass): onset strength 100 times a second as log-filtered spectral flux
(46 ms Hann frames, quarter-octave bands from 30 Hz to 16 kHz, `ln(1 + 1000 x amplitude)`, the positive rises summed; Böck,
Krebs and Schedl 2012), a 1 s moving average taken out and scaled to unit deviation; the tempo from its autocorrelation over
60-200 BPM, each period scored with its first four multiples and weighted by a log-Gaussian around 120 BPM one octave wide
(Ellis 2007), refined between lags by a parabola; the beats by Ellis's dynamic programming (tightness 100). The confidence is
the normalised autocorrelation at the beat period ("pulse clarity", Lartillot et al. 2008). A song shorter than 8 s, or whose
onset strength hardly moves (a steady tone), has none. The FFT is `realfft`.

Measured (`crates/audio/examples/automix_render.rs`, made-up songs of a kick, hats, a bass note and a pad at 48 kHz, written as
WAV files; the beats are read from a second render of the drums alone with the same plan): 124 into 128 BPM is mixed over 16
beats at 1.0324x, 124 into 63 BPM (half time) over 16 beats at 1.0163x, and in the sound the two songs' beats meet within
6 ms (mean -1 to -4 ms) during the overlap; at 30% of the overlap the second song's bass is 19 to 29 dB under the first's and at 70% the
first's is gone (-83 dB) while the second's is at its own level; 124 into 85 BPM gets an 11.25 s outro mix; two songs that run on are
joined at the exact frame. In every case the output is the first song up to the mix point and then all of the second from where
its sound begins: no frame lost or repeated, and no silence longer than 1 ms. The tests (`crates/audio/tests/automix.rs`,
`automix.rs`, `analysis.rs`) also cover: tempo read within 0.3 BPM and over 97% of beats within 15 ms for 96-140 BPM patterns,
noise and steady tones without a pulse, the plan for every case above, the crossover (bands add up flat within 0.01 dB, -6 dB
each at 180 Hz), the limiter (never over 0.98, untouched outside its lookahead, back to unity after the release), two copies of
one loud song mixed in phase staying under full scale, positions in song time through the bend, a measurement that arrives
after the songs were queued, and the whole pipeline reporting the first song's end where the mix begins. **Not checked:** how
the mixes sound with real music, how often the tempo reader is wrong on real songs (the confidence threshold of 0.3 was chosen
on made-up material), and bars or phrases (the beat tracker does not find the first beat of a bar, so a mix can begin
mid-phrase).

## Resilience

What happens when a stream arrives slower than it plays, or stops (`gapless.rs`, `http.rs`, `pipeline.rs`, `engine.rs`,
`pyxee_core::player`).

- **Readiness.** A song from the network starts only once `READY_SECS` (3 s) of it is downloaded ahead of the decoder,
  plus `GUARD_BYTES` (64 KiB, more than libav's 32 KiB read buffer), or once it is downloaded to its end. Seconds are
  turned into bytes from the stream's length and duration (320 kbps when either is unknown). The same holds after it ran
  dry and after a seek. The decoder never asks for bytes that are not there yet, so a read never blocks the producer:
  it waits, polling every 50 ms, and the device keeps getting silence. ExoPlayer, Android's media player, waits for
  2.5 s before starting and 5 s after running dry by default (`DefaultLoadControl`) [1]; 3 s is in the same range for a
  single audio stream that fills at the network's speed.
- **The next song waits its turn.** The song queued behind the one heard downloads only its first 512 KiB (one chunk:
  enough to open it and decode its start) until the one heard is downloaded to its end or 30 s (`LEAD_SECS`) ahead of
  its decoder. Before, it downloaded in full at once and took bandwidth from the song being heard on a slow line. A
  crossfade or beat-matched mix starts only when both songs are ready.
- **A clean cut.** When the buffer runs dry the last 8 ms (`CUT_FADE_MS`) before the gap fade out and the first 8 ms
  after it fade in, so neither edge clicks. A test plays a 440 Hz tone over a stream that stops and measures the
  largest step between samples at the cut: below 0.035 with the fade, 0.49 without.
- **Giving up and coming back.** After 12 s (`STARVE_LIMIT`) without sound the engine stops the song and reports
  `Interrupted` at the exact frame heard. A song that fails mid-play with a network or rate-limit error (the download
  gave up after 45 s, or the server kept answering 503) is treated the same once its last sample is heard, instead of
  being reported as stopped early and skipped. The player then shows the failure and tries again by itself after 2, 4,
  8, 16, then every 30 s, at most 24 times in a row (about eleven minutes), at the position it stopped; each attempt
  resolves the stream again and opens it at that offset. The window says the song will carry on by itself and offers
  **Retry now**; it shows no countdown. A song that could not start at all is tried again in the same way. Doubling
  the wait up to a cap is the usual way to retry a service that is down or overloaded without adding to its load [2];
  a 503 means the condition is expected to pass [3]. Pausing stops the attempts; pressing play tries at once.

Not checked here: a real slow or dropping network, a real audio device, and how the 8 ms fades sound by ear. libav reads
about 4 s of a stream while it opens it, so the readiness count overstates how far the decoder is and starts are
slightly later than 3 s ahead would need.

[1] Android Developers, *Media3 ExoPlayer `DefaultLoadControl`*,
`DEFAULT_BUFFER_FOR_PLAYBACK_MS` and `DEFAULT_BUFFER_FOR_PLAYBACK_AFTER_REBUFFER_MS`,
<https://developer.android.com/reference/androidx/media3/exoplayer/DefaultLoadControl>.
[2] M. Brooker, *Exponential Backoff And Jitter*, AWS Architecture Blog, 2015,
<https://aws.amazon.com/blogs/architecture/exponential-backoff-and-jitter/>. Pyxee adds no jitter: one listener's
attempts are spaced by seconds and go to one server.
[3] RFC 9110, *HTTP Semantics*, section 15.6.4 (503 Service Unavailable), <https://www.rfc-editor.org/rfc/rfc9110#section-15.6.4>.

## Seeking
A seek normally jumps inside the open source (see the engine steps above), so none of this applies. When it cannot, the
track is re-opened at the offset. Over a network that is slow, while the already-known next track is prepared
quickly; the first version let the next track win that race, so a forward seek played the next song instead. A prefetched
track now waits until the track being re-opened is queued, then follows it. `seeking_never_lets_the_next_track_play_first`
reproduces this with a slow local HTTP server (0.02 s of the seeked song before the next one cut in, before the fix).

## Logs and messages (added after the first Windows run)
`crates/app/src/logging.rs` writes `pyxee.log` (rotated at 2 MB, Taipei-time timestamps (fixed UTC+8, `+08:00`), panics included); the engine, sources and
audio crates log through the standard `log` facade. A song's life is traceable: `start`, `resolved` (format, codec, bitrate and
the host the stream comes from, never the full URL), `ready`, `audible`, `ended ... after N ms (expected M ms)`, and for failures
`could not start ...: <reason>` plus yt-dlp's own error output.

Skips are no longer silent. When a song is skipped because it cannot be played, or its stream ends long before its known length,
the UI shows a message naming the song and the reason ("... can't be played, so it was skipped: it isn't available ..."). Being
offline or rate limited is not announced (the player bar already shows it with a Retry).

## Fixes from the second Windows run
- Seeking after a gapless handover re-opened the song the session *started* with, so seeking in song 2 played song 1. A seek now
  re-opens the song that is audible (`seeking_after_a_gapless_advance_stays_on_the_song_that_is_playing`).
- If a stream cannot seek to a position, or a server ignores range requests, the engine used ffmpeg instead of treating the
  song as unplayable. *(Superseded: no ffmpeg process is ever started. A stream that cannot seek is re-opened and decoded up
  to the offset; a server that ignores range requests fails the song with a notice. See "In-process libav".)*

## WP1 fixes (third Windows run)

- **403 / stale URLs.** yt-dlp's `http_headers` travel with the stream (`StreamInfo.headers`) to `HttpRangeSource`
  (then also to ffmpeg, since removed). A 401/403/410 becomes `AudioError::UrlExpired` (at start and mid-play), so the usual re-resolve and resume-at-position path applies. A URL is cached only after it
  opened; a refused URL is evicted, re-resolved once, and never served from the cache again (Retry resolves fresh).
  The message is "YouTube refused to send it (HTTP 403)" (`Failure::Expired(Option<u16>)`).
- **Stream buffer.** `HttpRangeSource` downloads the whole song in the background (512 KiB range requests, retried with a short back-off), so the decoder reads from memory and a song that is fully downloaded finishes with no network. If the buffer runs dry the reader waits up to 45 s while the download keeps retrying; after that the song fails with a timeout. Files over 64 MiB are only buffered in a window around the playhead. A reply that is not a real range answer (not 206, or a `Content-Range` that does not start where asked) counts as a transient failure, so a server that ignores ranges cannot hand over the wrong bytes. A 4xx stops the download (the URL is expired or limited) and surfaces as before once the reader reaches the missing part. A read that is waiting for data gives up when the pipeline is flushed (`Pipeline::cancel_token`), so a stalled stream cannot freeze a skip or a seek; `push` and `clear_queued` only leave a note for the producer thread, so they never wait for it either.
- **Track details.** Resolving also reports artist, length and the largest cover. `EngineEvent::TrackDetails` fills an
  unknown artist, a missing length and a missing cover in the queue entry (a known artist/length is never overwritten) and
  `Library::refresh_track` updates a saved copy. An "Unknown artist" never erases a stored artist. The resolver's cover
  is the video's thumbnail, so it replaces only a still of the same video (`i.ytimg.com/vi/...`, made sharper); the album
  art a song was listed with is kept (`Track::fill`). An upload's thumbnail is whatever its uploader drew, a playlist's
  artwork for example, and it used to replace the song's cover once the song started.
- **Song versions first.** YouTube Music lists the same recording more than once: as the artist's own release, on
  compilations and in other people's playlists (each Art Track, `MUSIC_VIDEO_TYPE_ATV`, carries its release's cover, so
  a compilation's copy shows the compilation's cover), and as music videos and uploads, which carry a picture of the
  video. Before any YouTube entry is opened, its song version is looked up (`play_version`, `MusicSource::song_version`),
  at most once per key per session: one songs search for "title artist", taking the first song that is the same recording
  by the same artist (YouTube Music ranks the artist's own release first); else YouTube Music's own row for the video (the
  first row of its radio), which is the song itself or, for a music video, wrapped with the song it pairs with
  (`counterpart`, as ytmusicapi reads it). Titles are compared with video notes dropped ("(Official Video)", "[Lyrics]",
  "- Official Audio", "(feat. X)") but with everything that names a different recording kept ("Live at...", "Acoustic",
  "Remix"), so a live video is never swapped for the studio song; an upload's "Artist - Title" is read both ways, since
  its channel is often not the artist. The song's stream is the one opened, and the queue entry becomes the song
  (`TrackDetails::version`: key, title, artist, length, cover), so it is shown, saved, scrobbled and given lyrics as the
  song. Without a song version, or when the question fails, the entry plays as it is. The cost is one request per song
  per session (two when the search finds nothing), made while the song before it plays. Players built on a catalogue do
  the same: Spotube takes artwork and metadata from Spotify and only the audio from YouTube, and InnerTune and its
  successors use YouTube Music's catalogue rows.
- **Logs** use Taipei time (fixed UTC+8, written `2026-10-12 21:30:00.123+08:00`).
- **Queue.** `Command::MoveUpcoming` reorders Up next in play order (under shuffle the list the user arranged is left alone).

Needs your PC: that yt-dlp's headers really cure the 403 for `yt:Ni5jPjvGxtw`; that songs-only search results show
the artist after the song starts.

## Rate-limit guard and in-process libav

**Why 429s happened.** Search (`spawn_blocking`) and the engine (one `thread::spawn` per resolve, prefetch and radio) all
called one shared `run_tool`, which started yt-dlp immediately. Skipping through songs or searching while a song loaded ran
several yt-dlp processes at once, each making several requests of its own.

**The gate** (`crates/sources/src/gate.rs`, one per `YtDlpSource`, so it covers every yt-dlp run: search, resolve, prefetch and radio; the direct requests to YouTube's own endpoints (`player`, `next`, search, browse) take no turn and no gap, and are not counted in the budget, but a cooldown refuses them and a rate limit in their answer starts one):
- one yt-dlp run at a time; a 1 s quiet gap after each run ends (0.25 s before a search or the song being played: `GateConfig::interactive_gap`); the line is ordered by urgency (`gate::Priority`): searches and the song being played go before background work (shelves, similar songs, the next song's address), newest first within each kind;
- an hourly budget (`GateConfig::hourly_budget`, 150 over a rolling hour): YouTube's limit is a count per hour (yt-dlp's wiki puts it near 300 videos an hour for a guest, about 2000 with an account), so a short gap alone cannot keep a long burst under it. Every run counts. Once half the budget is used, background runs are spaced to the hourly rate (24 s apart); once all of it is used they are refused (`RateLimited`, no cooldown started) until the hour has room again. A search or a song the listener picked is never refused by the budget. 150 is a judgment (half the published guest figure), not a measured threshold;
- a search is answered from a 10-minute session cache when the same query and filter are asked again (no run), and after the songs page has answered with bare titles once, Songs searches skip it for 30 minutes (one run instead of two);
- after a rate-limit answer (HTTP 429, HTTP 403 from YouTube, "too many requests", "Sign in to confirm you're not a bot"), new runs are refused at once with
  `SourceError::RateLimited` for 2 minutes, including callers already waiting, so there is no retry storm. If the next
  run after that is rate limited again, the cooldown doubles (2, 4, 8, 16, then 30 minutes at most: `GateConfig::max_cooldown`),
  and a run that succeeds starts it over. The player already treats `RateLimited` as transient (it stops with a Retry; a
  failed prefetch is not retried);
- search-box suggestions are not yt-dlp runs (a different Google endpoint), so they have their own small guard in
  `suggest::Suggester`: the search box waits 300 ms after the last keystroke, a prefix already asked is answered from
  memory for 10 minutes, and after a rate-limit answer nothing is asked for 1 minute (doubling, up to 15);
- the newest waiter goes first: the engine never cancels the worker of a song you skipped, so without this the song you
  landed on would wait behind every stale resolve (those still run afterwards).
Log lines: `yt-dlp <op> waited ...` (waits over 250 ms), `yt-dlp was rate limited: new runs are refused for ...`, `yt-dlp
<op> refused: rate-limit cooldown, ... left`, and at start `yt-dlp: using the cookie file ...` / `reading cookies from the
<browser> browser` (never the path or profile). Cookies: `PYXEE_COOKIES` and `PYXEE_COOKIES_FROM_BROWSER` (see development.md), read by developer builds only; a release never signs in.
Cookies do not help if the IP address itself is blocked.

**Transient or permanent** (`classify_stderr`, `AudioError`, `LyricsError`). A transient failure keeps the song selected with a
Retry and burns no tracks; a permanent one skips (at most 3 in a row). Transient: yt-dlp 429 / 403 / bot check (`RateLimited`),
yt-dlp 5xx and a yt-dlp run that hits its 40 s timeout (`Offline`), a stream server's HTTP 429 (`AudioError::RateLimited`),
network errors. Permanent: unavailable, age-restricted (the age gate is *not* a rate limit), a refused stream URL after its
re-resolves, undecodable media. An out-of-date yt-dlp is named as such. A stream that fails mid-song says why in words
(`stopped_early_notice`).
Lyrics (`crates/lyrics`): 429 is `RateLimited` (honours `Retry-After`, 1 s to 10 min, default 60 s), 401/403 `Blocked`, 5xx
`Unavailable`; each pauses lookups (`Cooldown`: 60 s default, 5 min blocked, 30 s failing) so flipping songs cannot hammer a
service that refused the app. Lyrics never affect playback.

**In-process libav.** No `ffmpeg` process is started, ever: the build, the installer and `cargo xtask tools` carry no ffmpeg
executable (`check-windows.ps1` proves it with a fake `ffmpeg.exe` first on `PATH`). Decoding is libavformat/libavcodec/
libswresample from a minimal **static, LGPL-only** FFmpeg (pinned commit, `scripts/build-ffmpeg.sh`; `cargo xtask ffmpeg`
runs it, and `cargo xtask installer` does too), linked through the small C shim `crates/audio/csrc/pxdec.c`. It has audio
decoders and demuxers only, for the formats below, no network protocols (HTTP stays in Rust: `HttpRangeSource` feeds
libavformat through read/seek callbacks), no filters, devices or programs.
- Decoders: Opus, AAC (LC), MP3, FLAC, Vorbis, ALAC, PCM. Containers: WebM/Matroska, MP4/M4A, Ogg, MP3, FLAC, WAV, ADTS, AIFF.
- `FORMAT_SELECTOR` in `ytdlp.rs` asks for `bestaudio[ext=webm][acodec=opus][protocol=https][audio_channels<=?2]`, then
  `bestaudio[ext=m4a][acodec^=mp4a.40.2][protocol=https][audio_channels<=?2]`, then one catch-all alternative restricted to
  what is built in: `acodec` in opus, vorbis, flac, mp3 or alac, `ext` in webm, ogg, opus, mka, flac, mp3 or m4a (regular
  expressions with `~=`), still `protocol=https` and stereo or less. `mp4a.40.2` = AAC-LC (HE-AAC, itag 139, is not
  built in, so the catch-all never matches it); `audio_channels<=?2` keeps stereo (the `?` must follow the operator);
  `protocol=https` = one plain file for range requests, not an HLS/DASH manifest. Never add a codec or container that is
  not in the lists above. If YouTube offers nothing that matches, the song is skipped with "YouTube offered no audio
  stream this player can decode", which now also says to try Settings > Updates > Update yt-dlp (an old yt-dlp is a
  common cause); nothing is fetched to say so. The string must stay one plain literal (release.yml extracts it with a regex).
- Gapless: libav applies the container's encoder delay and padding, so Opus (Ogg and WebM) joins to the exact sample count.
  AAC in M4A is not fully trimmed by libav (plain files keep tail padding; YouTube-style fragmented files declare none), so
  quiet edges (max 2112 frames) are still trimmed for AAC only, on top of whatever libav did.
- A live YouTube join can show seconds of digital silence (`silence-at-join` in `check-windows`, INFO). That is the recordings' own
  fade-out/fade-in or padding, not the player: the join itself is proven by `gapless-join-contiguous` (track 1 ends on the very frame
  track 2 starts), `gapless-total-length` (rendered length matches the two durations) and the fixture test
  `two_tracks_play_in_order_gaplessly_and_playback_ends` (no silence run of 8+ frames).
- Seeking is in place for every format. Opus needs its 80 ms pre-roll after a seek: the decoder starts that much early and the
  lead-in is discarded, so Ogg Opus lands bit-exact (`crates/audio/tests/opus.rs`). Matroska timestamps are whole
  milliseconds, so a WebM seek lands within 1 ms (48 frames). A stream that cannot seek in place is re-opened and decoded
  through the offset (`LibavSource::skip_ms`). A server that ignores range requests fails the song.
- Output is always stereo `f32` at the stream's own rate (libswresample downmixes surround); `rubato` still resamples to the device.
- Updating FFmpeg: change the tag and commit in `scripts/build-ffmpeg.sh`, then rerun `cargo xtask ffmpeg`; the C shim is the
  only code that touches libav structs. FFmpeg is LGPL and linked statically; the source is public and `scripts/build-ffmpeg.sh` rebuilds it, which
  is what lets anyone relink, and the LGPL text and notice ship with the app (`crates/app/licenses/`).
The `*_frag.m4a` test fixtures were made once, with ffmpeg as a dev-time tool, by stream-copying the plain m4a fixtures
into a fragmented layout (500 ms fragments, empty moov, global sidx); nothing at runtime uses it.

