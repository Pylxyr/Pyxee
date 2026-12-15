//! The real output device (WASAPI shared mode on Windows, through cpal).

use crate::AudioError;
use crate::pipeline::Consumer;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// What an output is to the listener: something only they hear (earphones, earbuds, a headset) or something the room
/// hears (speakers, a monitor, a TV).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputKind {
    /// Speakers, a display, a line out, or a device that does not say.
    #[default]
    Room,
    /// Headphones, earphones or earbuds, wired or Bluetooth (and a Bluetooth output of any other kind).
    Headphones,
    /// A headset's call side: a Bluetooth headset's hands-free output, or a USB headset with a microphone. Worn like
    /// headphones; for Bluetooth earbuds it is the low-quality voice output, so their headphones output comes first.
    Headset,
}

impl OutputKind {
    /// Worn by the listener: what Pyxee plays on whenever one is connected.
    #[must_use]
    pub fn is_personal(self) -> bool {
        self != Self::Room
    }
}

/// An output device as the system knows it. The id is cpal's stable device id (the same for the same device across
/// restarts, and different for two devices that happen to share a name); the name is what the listener sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceIdent {
    pub id: String,
    pub name: String,
    pub kind: OutputKind,
}

/// The kind of an output from what the system says of it: its form (headphones, headset), how it is connected
/// (Bluetooth), and, for a device that says neither, its name.
fn kind_of(
    device_type: cpal::DeviceType,
    interface: cpal::InterfaceType,
    name: &str,
) -> OutputKind {
    use cpal::DeviceType as T;
    match device_type {
        T::Headphones | T::Earpiece | T::HearingAid => OutputKind::Headphones,
        T::Headset | T::Handset => OutputKind::Headset,
        _ if interface == cpal::InterfaceType::Bluetooth => OutputKind::Headphones,
        T::Unknown if sounds_personal(name) => OutputKind::Headphones,
        _ => OutputKind::Room,
    }
}

/// Whether a device's name says it is worn: for systems that do not say what kind of output a device is.
fn sounds_personal(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        "headphone",
        "headset",
        "earphone",
        "earbud",
        "buds",
        "airpods",
        "hands-free",
        "handsfree",
        "bluez",
        "bluetooth",
    ]
    .iter()
    .any(|w| name.contains(w))
}

fn ident_of(device: &cpal::Device) -> DeviceIdent {
    let description = device.description().ok();
    let name = description
        .as_ref()
        .map_or_else(|| "unknown device".into(), |d| d.name().to_string());
    let kind = description.as_ref().map_or(OutputKind::Room, |d| {
        kind_of(d.device_type(), d.interface_type(), d.name())
    });
    // A device that cannot tell its id is told apart by its name, which is all that was available before cpal 0.18.
    let id = device
        .id()
        .map_or_else(|_| name.clone(), |id| id.to_string());
    DeviceIdent { id, name, kind }
}

/// The output devices the system offers right now, each with whether it is the system default. A system that cannot
/// list its devices gives an empty list.
#[must_use]
pub fn list_outputs() -> Vec<(DeviceIdent, bool)> {
    let host = cpal::default_host();
    let default = host.default_output_device().map(|d| ident_of(&d).id);
    let Ok(devices) = host.output_devices() else {
        return Vec::new();
    };
    devices
        .map(|d| {
            let ident = ident_of(&d);
            let is_default = default.as_deref() == Some(ident.id.as_str());
            (ident, is_default)
        })
        .collect()
}

/// The output device with this id, when it is connected.
fn find_output(id: &str) -> Option<cpal::Device> {
    cpal::default_host()
        .output_devices()
        .ok()?
        .find(|d| ident_of(d).id == id)
}

/// Whether the output device with this id is connected right now.
#[must_use]
pub fn output_connected(id: &str) -> bool {
    find_output(id).is_some()
}

/// Why a stream stopped playing. Either way it is dead: open a new one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamStop {
    /// The system wants the output opened again and has a device for it. On Windows this is how a change of the default
    /// output arrives (the stream does not move by itself).
    Reopen(String),
    /// The stream broke: the device is gone, taken, or something else failed.
    Broken(String),
}

pub struct DeviceInfo {
    device: cpal::Device,
    config: cpal::SupportedStreamConfig,
    ident: DeviceIdent,
}

impl DeviceInfo {
    /// The system default output device.
    pub fn default_output() -> Result<Self, AudioError> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| AudioError::Unsupported("no audio output device found".into()))?;
        let config = device
            .default_output_config()
            .map_err(|e| open_failure("cannot read the device format", &e))?;
        let ident = ident_of(&device);
        Ok(Self {
            device,
            config,
            ident,
        })
    }

    /// The device the listener chose (by id) when it is connected and can be opened; otherwise the system default, so a
    /// chosen device that is unplugged never leaves the player silent.
    pub fn output(preferred: Option<&str>) -> Result<Self, AudioError> {
        if let Some(id) = preferred
            && let Some(device) = find_output(id)
            && let Ok(config) = device.default_output_config()
        {
            let ident = ident_of(&device);
            return Ok(Self {
                device,
                config,
                ident,
            });
        }
        Self::default_output()
    }

    #[must_use]
    pub fn rate(&self) -> u32 {
        self.config.sample_rate()
    }

    /// Which device this is (used to notice that the default output changed).
    #[must_use]
    pub fn ident(&self) -> &DeviceIdent {
        &self.ident
    }

    /// The current default output device without opening it; `None` when there is none. Cheap enough to poll about
    /// twice a second.
    #[must_use]
    pub fn default_ident() -> Option<DeviceIdent> {
        let device = cpal::default_host().default_output_device()?;
        Some(ident_of(&device))
    }

    /// Starts the stream, pulling from `consumer`. Keep the returned value alive to keep playing: dropping it stops the
    /// stream. (cpal 0.18 streams are `Send + Sync`, so it may be moved to another thread; the app keeps it on the
    /// thread that opens and replaces it.)
    pub fn start(self, consumer: Consumer) -> Result<Output, AudioError> {
        self.start_with(consumer, |e| log::error!("audio stream stopped: {e:?}"))
    }

    /// Like `start`, and `on_stop` is called (from an audio thread) with the reason when the stream *stops*, for
    /// example when the device is unplugged. A glitch that the stream survives (see [`fault`]) is only logged.
    pub fn start_with(
        self,
        consumer: Consumer,
        on_stop: impl Fn(StreamStop) + Send + 'static,
    ) -> Result<Output, AudioError> {
        let ident = self.ident.clone();
        let callbacks = Arc::new(AtomicU64::new(0));
        let rate = self.rate();
        let cfg = self.config.config();
        let fail = move |e: cpal::Error| match fault(e.kind(), cfg!(target_os = "android")) {
            Fault::Harmless => match e.kind() {
                cpal::ErrorKind::RealtimeDenied => log::warn!("audio stream: {e}"),
                cpal::ErrorKind::DeviceChanged => {
                    log::info!("audio stream followed the system: {e}");
                }
                _ => log::debug!("audio stream glitch: {e}"),
            },
            Fault::Reopen => on_stop(StreamStop::Reopen(e.to_string())),
            Fault::Fatal => on_stop(StreamStop::Broken(e.to_string())),
        };
        let feed = Feed {
            consumer,
            calls: Arc::clone(&callbacks),
            rate: u64::from(rate),
        };
        // cpal 0.18 may pick any of these as a device's default format (it ranks 24 and 32-bit integers above 16-bit),
        // and a device chosen in Settings may offer nothing else.
        let d = &self.device;
        let stream = match self.config.sample_format() {
            SampleFormat::F32 => build(d, cfg, feed, fail, |s: f32| s),
            SampleFormat::F64 => build(d, cfg, feed, fail, f64::from),
            SampleFormat::I8 => build(d, cfg, feed, fail, integer::<i8>),
            SampleFormat::I16 => build(d, cfg, feed, fail, integer::<i16>),
            SampleFormat::I24 => build(d, cfg, feed, fail, integer::<cpal::I24>),
            SampleFormat::I32 => build(d, cfg, feed, fail, integer::<i32>),
            SampleFormat::I64 => build(d, cfg, feed, fail, integer::<i64>),
            SampleFormat::U8 => build(d, cfg, feed, fail, integer::<u8>),
            SampleFormat::U16 => build(d, cfg, feed, fail, integer::<u16>),
            SampleFormat::U24 => build(d, cfg, feed, fail, integer::<cpal::U24>),
            SampleFormat::U32 => build(d, cfg, feed, fail, integer::<u32>),
            SampleFormat::U64 => build(d, cfg, feed, fail, integer::<u64>),
            other => {
                return Err(AudioError::Unsupported(format!(
                    "unsupported device sample format {other:?}"
                )));
            }
        }
        .map_err(|e| open_failure("cannot open the output device", &e))?;
        // cpal 0.18 no longer starts a stream by itself.
        stream
            .play()
            .map_err(|e| open_failure("cannot start the output", &e))?;
        Ok(Output {
            _stream: stream,
            ident,
            rate,
            callbacks,
        })
    }
}

/// Triangular (TPDF) dither of one step of an integer device format, so that rounding to it adds a steady, faint noise
/// instead of distortion that follows the music (see Lipshitz, Wannamaker and Vanderkooy, "Quantization and Dither",
/// J. Audio Eng. Soc. 40, 1992). Audio that already sits exactly on the device's steps (a 16-bit file played at full
/// volume on a 16-bit device, or silence) is passed on untouched, so it stays bit-exact.
pub(crate) struct Dither {
    /// The value of one step is `1 / scale`.
    scale: f32,
    state: u32,
}

impl Dither {
    pub(crate) fn new(bits: u32) -> Self {
        Self {
            scale: (1u32 << (bits - 1)) as f32,
            state: 0x9E37_79B9,
        }
    }

    /// The dither for a device format that has integer steps coarse enough to matter (up to 24 bits).
    fn for_format(format: SampleFormat) -> Option<Self> {
        match format {
            SampleFormat::I8 | SampleFormat::U8 => Some(Self::new(8)),
            SampleFormat::I16 | SampleFormat::U16 => Some(Self::new(16)),
            SampleFormat::I24 | SampleFormat::U24 => Some(Self::new(24)),
            _ => None,
        }
    }

    /// Uniform in [0, 1) (xorshift32: cheap, and its quality is far beyond what dither needs).
    fn uniform(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Rounds `samples` to the device's steps, with dither unless they are on the steps already.
    pub(crate) fn apply(&mut self, samples: &mut [f32]) {
        let scale = self.scale;
        if samples.iter().all(|s| (s * scale).fract() == 0.0) {
            return;
        }
        for s in samples {
            let noise = self.uniform() - self.uniform();
            *s = (*s * scale + noise).round() / scale;
        }
    }
}

/// What every device callback needs, whatever the device's sample format.
struct Feed {
    consumer: Consumer,
    calls: Arc<AtomicU64>,
    rate: u64,
}

/// Builds the stream for a device whose samples are `T`, made from the engine's by `conv`.
fn build<T: SizedSample + Default>(
    device: &cpal::Device,
    cfg: cpal::StreamConfig,
    feed: Feed,
    fail: impl FnMut(cpal::Error) + Send + 'static,
    conv: impl Fn(f32) -> T + Send + 'static,
) -> Result<Stream, cpal::Error> {
    let ch = usize::from(cfg.channels);
    let mut scratch: Vec<f32> = Vec::with_capacity(16 * 1024);
    let mut dither = Dither::for_format(T::FORMAT);
    let mut tap = crate::meter::Tap::new(u32::try_from(feed.rate).unwrap_or(48_000));
    device.build_output_stream(
        cfg,
        move |data: &mut [T], info| {
            feed.calls.fetch_add(1, Ordering::Relaxed);
            let latency = latency_frames(info, feed.rate);
            scratch.resize(data.len() / ch * 2, 0.0);
            feed.consumer.pull(&mut scratch, latency);
            tap.measure(&scratch);
            if let Some(d) = dither.as_mut() {
                d.apply(&mut scratch);
            }
            spread(&scratch, ch, data.chunks_exact_mut(ch), &conv);
        },
        fail,
        None,
    )
}

/// An engine sample as an integer device sample. Clipped just below full scale first: the conversion does not check the
/// range, and a 24-bit sample of exactly 1.0 would wrap around to the loudest negative value.
fn integer<T: FromSample<f32>>(s: f32) -> T {
    T::from_sample_(s.clamp(-1.0, 1.0 - f32::EPSILON))
}

fn latency_frames(info: &cpal::OutputCallbackInfo, rate: u64) -> u64 {
    let ts = info.timestamp();
    // Saturates to zero when the playback instant is not after the callback instant.
    ts.playback.duration_since(ts.callback).as_micros() as u64 * rate / 1_000_000
}

/// What a stream error means for the stream that reported it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// The stream goes on playing: nothing to rebuild.
    Harmless,
    /// The system ended the stream and can open another at once.
    Reopen,
    /// The stream is dead, or must be opened again.
    Fatal,
}

/// What a stream error means. `android`: on a phone, `AAudio` disconnects a stream whenever the route changes (headphones
/// in or out, Bluetooth on or off) and cpal reports that as `DeviceNotAvailable`; a phone always has an output, so that
/// is a stream to reopen on the new route, not a lost device. (Pausing when headphones come out is the playback
/// service's job, on Android's "becoming noisy" broadcast.) A reopen that fails again at once still counts as lost.
fn fault(kind: cpal::ErrorKind, android: bool) -> Fault {
    use cpal::ErrorKind as K;
    match kind {
        K::DeviceNotAvailable if android => Fault::Reopen,
        // Reported *while the stream goes on*: a buffer under- or overrun (a glitch), a refused real-time priority
        // (it plays, with more risk of glitches), and a change of the route that the stream follows by itself.
        K::Xrun | K::RealtimeDenied | K::DeviceChanged => Fault::Harmless,
        // cpal 0.18.2 reports a changed default output on Windows this way (0.18.0 called it `DeviceChanged`).
        K::StreamInvalidated => Fault::Reopen,
        // Gone, invalidated, or not told apart from that. `ErrorKind` can grow: a kind not known yet counts as fatal,
        // because a rebuild that was not needed costs a moment and a dead stream that nobody noticed costs the music.
        _ => Fault::Fatal,
    }
}

/// A sentence about why a device could not be used, for the kinds of failure that have a usual reason.
fn hint(kind: cpal::ErrorKind) -> Option<&'static str> {
    use cpal::ErrorKind as K;
    match kind {
        K::DeviceNotAvailable => Some("the device is not available (unplugged or disabled)"),
        K::DeviceBusy => Some("another program is using the device"),
        K::PermissionDenied => Some("the system did not allow access to the audio device"),
        K::UnsupportedConfig => Some("the device does not support the format"),
        K::HostUnavailable => Some("the system's audio service is not running"),
        _ => None,
    }
}

fn open_failure(what: &str, e: &cpal::Error) -> AudioError {
    AudioError::Unsupported(match hint(e.kind()) {
        Some(h) => format!("{what}: {h} ({e})"),
        None => format!("{what}: {e}"),
    })
}

/// Copies stereo frames into device frames of `ch` channels: a mono device gets both sides mixed, and channels past the
/// first two stay silent.
fn spread<'a, T: SizedSample + 'a>(
    stereo: &[f32],
    ch: usize,
    frames: impl Iterator<Item = &'a mut [T]>,
    conv: impl Fn(f32) -> T,
) {
    for (frame, pair) in frames.zip(stereo.as_chunks::<2>().0) {
        let [left, right] = *pair;
        if ch == 1 {
            frame[0] = conv(f32::midpoint(left, right));
        } else {
            frame.fill(T::EQUILIBRIUM);
            frame[0] = conv(left);
            frame[1] = conv(right);
        }
    }
}

pub struct Output {
    _stream: Stream,
    ident: DeviceIdent,
    rate: u32,
    callbacks: Arc<AtomicU64>,
}

impl Output {
    /// The device this stream plays on.
    #[must_use]
    pub fn ident(&self) -> &DeviceIdent {
        &self.ident
    }

    #[must_use]
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// How many times the device has asked for audio since this stream started (it stops growing when the device
    /// is gone without having said so).
    #[must_use]
    pub fn callbacks(&self) -> u64 {
        self.callbacks.load(Ordering::Relaxed)
    }
}

impl Drop for Output {
    /// The stream ends, so nothing is heard: the meter falls to zero instead of holding the last buffer's levels.
    fn drop(&mut self) {
        crate::meter::LEVELS.silence();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpal::ErrorKind as K;

    #[test]
    fn earphones_headsets_and_bluetooth_are_worn_and_speakers_are_not() {
        use super::{OutputKind, kind_of};
        use cpal::{DeviceType as T, InterfaceType as I};
        assert_eq!(
            kind_of(T::Headphones, I::BuiltIn, "Speakers"),
            OutputKind::Headphones
        );
        assert_eq!(
            kind_of(T::Headset, I::Bluetooth, "Buds Hands-Free"),
            OutputKind::Headset
        );
        assert_eq!(
            kind_of(T::Speaker, I::Bluetooth, "Party box"),
            OutputKind::Headphones
        );
        assert_eq!(
            kind_of(T::Speaker, I::BuiltIn, "Speakers"),
            OutputKind::Room
        );
        assert_eq!(kind_of(T::Unknown, I::Hdmi, "LG TV"), OutputKind::Room);
        assert_eq!(
            kind_of(T::Unknown, I::Unknown, "Galaxy Buds2"),
            OutputKind::Headphones
        );
        assert_eq!(
            kind_of(T::Unknown, I::Unknown, "Built-in Audio Analog Stereo"),
            OutputKind::Room
        );
        assert!(OutputKind::Headset.is_personal() && !OutputKind::Room.is_personal());
    }

    #[test]
    fn a_glitch_the_stream_survives_is_not_a_lost_device() {
        for kind in [K::Xrun, K::RealtimeDenied, K::DeviceChanged] {
            assert_eq!(fault(kind, false), Fault::Harmless, "{kind:?}");
            assert_eq!(fault(kind, true), Fault::Harmless, "{kind:?}");
        }
    }

    #[test]
    fn a_stream_that_is_gone_or_unknown_is_rebuilt() {
        for kind in [
            K::DeviceNotAvailable,
            K::HostUnavailable,
            K::BackendError,
            K::DeviceBusy,
            K::ResourceExhausted,
            K::Other,
        ] {
            assert_eq!(fault(kind, false), Fault::Fatal, "{kind:?}");
        }
    }

    #[test]
    fn a_stream_the_system_wants_reopened_is_not_a_lost_device() {
        assert_eq!(fault(K::StreamInvalidated, false), Fault::Reopen);
        assert_eq!(fault(K::StreamInvalidated, true), Fault::Reopen);
    }

    #[test]
    fn on_a_phone_a_disconnected_stream_moves_to_the_new_route() {
        assert_eq!(fault(K::DeviceNotAvailable, true), Fault::Reopen);
        for kind in [K::HostUnavailable, K::BackendError, K::Other] {
            assert_eq!(fault(kind, true), Fault::Fatal, "{kind:?}");
        }
    }

    fn spread_into<T: SizedSample>(stereo: &[f32], ch: usize, conv: impl Fn(f32) -> T) -> Vec<T> {
        let mut out = vec![T::EQUILIBRIUM; stereo.len() / 2 * ch];
        spread(stereo, ch, out.chunks_exact_mut(ch), conv);
        out
    }

    #[test]
    fn a_mono_device_hears_both_sides() {
        let out = spread_into(&[0.5, -0.1, 0.0, 0.8], 1, |s| s);
        assert_eq!(out, [0.2, 0.4]);
    }

    #[test]
    fn extra_channels_stay_silent_even_where_silence_is_not_zero() {
        let out = spread_into(&[1.0, -1.0], 4, integer::<u8>);
        assert_eq!(out, [255, 0, 128, 128]);
    }

    #[test]
    fn full_scale_and_beyond_clip_without_wrapping_around() {
        for s in [1.0f32, 1.5] {
            assert_eq!(integer::<i16>(s), i16::MAX);
            assert_eq!(integer::<cpal::I24>(s).inner(), 8_388_607);
            assert!(integer::<i32>(s) > 2_147_000_000);
        }
        assert_eq!(integer::<cpal::I24>(-1.5).inner(), -8_388_608);
        assert_eq!(integer::<i16>(0.0), 0);
    }

    #[test]
    fn the_usual_reasons_are_told_in_words() {
        assert!(hint(K::DeviceBusy).unwrap().contains("another program"));
        assert!(hint(K::DeviceNotAvailable).unwrap().contains("unplugged"));
        assert!(hint(K::PermissionDenied).is_some());
        assert_eq!(hint(K::Other), None);
    }

    /// The stream and what holds it may be handed to another thread (cpal 0.18).
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn the_output_may_move_between_threads() {
        fn needs<T: Send + Sync>() {}
        needs::<Output>();
    }

    #[test]
    fn dither_leaves_audio_on_the_device_steps_bit_exact() {
        let mut d = Dither::new(16);
        let mut s: Vec<f32> = (-5..5).map(|i| i as f32 / 32_768.0).collect();
        let before = s.clone();
        d.apply(&mut s);
        assert_eq!(s, before);
    }

    #[test]
    fn dither_keeps_a_level_below_one_step_alive_on_average() {
        // A constant quarter of a step: rounding alone would turn it into silence; with TPDF dither its mean survives
        // and every sample is on the device's steps.
        let step = 1.0 / 32_768.0;
        let mut d = Dither::new(16);
        let mut s = vec![0.25 * step; 200_000];
        d.apply(&mut s);
        let mean = s.iter().sum::<f32>() / s.len() as f32 / step;
        assert!((mean - 0.25).abs() < 0.01, "{mean}");
        for v in &s {
            let k = v / step;
            assert!((k - k.round()).abs() < 1e-3 && k.abs() <= 2.0, "{k}");
        }
    }
}
