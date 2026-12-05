//! The audio device both engines play on (`output` feature): one `cpal`
//! output stream whose callback owns a [`Mix`]. The program's thread
//! reaches the mix only through a channel of commands, so the callback
//! never waits on a lock the program holds.
//!
//! [`chip8::Output`](crate::chip8::Output), [`advanced::Output`](crate::advanced::Output)
//! and [`advanced::LiveOutput`](crate::advanced::LiveOutput) are each a
//! [`Device`] running one of this crate's mixes. A program that mixes
//! something of its own in the same callback, a mixer and a live studio
//! under one soft limit on one clock, implements `Mix` itself and opens a
//! `Device` on it, instead of carrying a stream of its own:
//!
//! ```no_run
//! use sonomorph::advanced::{Command, Mixer, Sound};
//! use sonomorph::output::{Device, Mix};
//!
//! # #[derive(Clone, Copy, PartialEq)] enum Cue { Jump }
//! # impl Sound for Cue { fn clip(self) -> sonomorph::advanced::Clip { sonomorph::advanced::Clip::MuLaw(&[]) } }
//! /// What the program sends its callback.
//! enum Msg {
//!     Mixer(Command<Cue>),
//!     Pause(bool),
//! }
//!
//! /// The effects mixer, and whatever else the program renders.
//! struct Band {
//!     mixer: Mixer<Cue>,
//!     paused: bool,
//! }
//!
//! impl Mix for Band {
//!     type Command = Msg;
//!
//!     fn apply(&mut self, msg: Msg) {
//!         match msg {
//!             Msg::Mixer(command) => self.mixer.apply(command),
//!             Msg::Pause(paused) => self.paused = paused,
//!         }
//!     }
//!
//!     fn render(&mut self, out: &mut [f32], channels: usize) {
//!         if self.paused {
//!             out.fill(0.0);
//!         } else {
//!             self.mixer.render(out, channels);
//!         }
//!     }
//! }
//!
//! let device = Device::open(|rate| Band { mixer: Mixer::new(rate), paused: false })?;
//! device.send(Msg::Mixer(Command::Play { sound: Cue::Jump, gain: 1.0, pan: 0.0, pitch: 1.0, duck: 0.0 }));
//! # Ok::<(), sonomorph::output::OutputError>(())
//! ```

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, FromSample, SampleFormat, SizedSample, SupportedBufferSize};

/// Why the device could not be opened. A program should carry on silent.
///
/// Open to growth: a minor release may add a variant, so a `match` on it
/// needs a wildcard arm (see `docs/compatibility.md`).
#[derive(Debug)]
#[non_exhaustive]
pub enum OutputError {
    /// The host has no output device (a headless machine).
    NoDevice,
    /// No output device's name contains the name asked for
    /// ([`DeviceConfig::device`]); [`device_names`] lists them.
    NoSuchDevice(String),
    /// The device's sample format is one the mixer does not write.
    UnsupportedFormat(String),
    /// The device refused: its configuration, the stream or playback.
    Device(String),
}

impl fmt::Display for OutputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDevice => f.write_str("no audio output device"),
            Self::NoSuchDevice(name) => write!(f, "no audio output device named {name:?}"),
            Self::UnsupportedFormat(format) => write!(f, "unsupported sample format {format}"),
            Self::Device(err) => f.write_str(err),
        }
    }
}

impl std::error::Error for OutputError {}

/// What runs in the device's callback: this crate's mixers, or a
/// program's own.
///
/// Both methods run on the audio thread, once a buffer: `apply` for every
/// command the program sent since the last buffer, then `render` for the
/// buffer. Neither may block, and neither should allocate or free: a
/// mixer reserves what it needs when it is built, on the program's thread
/// (the `make` closure of [`Device::open`] runs there), and hands
/// anything it is done with back to the program rather than dropping it.
pub trait Mix: Send + 'static {
    /// What the program sends it through [`Device::send`].
    type Command: Send + 'static;

    /// Carries out one command, before the next buffer.
    fn apply(&mut self, command: Self::Command);

    /// Fills `out` (interleaved, `channels` per frame) with the next
    /// buffer, overwriting it. Samples are nominal -1 to 1; the device
    /// converts to its own format.
    fn render(&mut self, out: &mut [f32], channels: usize);
}

/// Which output device to open, and with what buffer. The default asks
/// for the host's default device at its default buffer, which is what
/// [`Device::open`] does.
///
/// ```no_run
/// use sonomorph::output::DeviceConfig;
///
/// let mut config = DeviceConfig::default();
/// config.device = Some("Scarlett".into()); // a part of the name, as the host lists it
/// config.buffer_frames = Some(128);        // asked of the device; it may refuse
/// ```
#[derive(Debug, Default, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DeviceConfig {
    /// A part of the device's name, as the host lists it
    /// ([`device_names`]), matched without regard to case; the first
    /// device whose name contains it is opened. `None`: the default
    /// device.
    pub device: Option<String>,
    /// Frames a buffer, asked of the device. `None`: the device's own
    /// default. A device that cannot give what is asked refuses the
    /// stream ([`OutputError::Device`]): the program falls back to the
    /// default itself.
    pub buffer_frames: Option<u32>,
}

/// The names of the host's output devices, as [`DeviceConfig::device`]
/// matches them, in the host's order. Empty where there is none, or the
/// host cannot list them.
pub fn device_names() -> Vec<String> {
    cpal::default_host()
        .output_devices()
        .map(|devices| {
            devices
                .filter_map(|d| d.description().ok())
                .map(|d| d.name().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// An open stream and the way to its mix: the default output device,
/// playing until this is dropped.
///
/// Commands wait in a queue of [`COMMAND_QUEUE`] places that the callback
/// drains before every buffer. The queue is allocated when the device is
/// opened and never again: neither side of it touches the heap, so the
/// callback keeps the contract [`Mix`] states. A program that fills it
/// between two buffers loses the overflow and learns of it from
/// [`dropped`](Self::dropped).
pub struct Device<C> {
    // Dropping the stream stops the sound; it lives as long as `Device`.
    // `None`: a silent device ([`Device::open_or_silent`]).
    _stream: Option<cpal::Stream>,
    commands: SyncSender<C>,
    /// Commands a full queue refused.
    dropped: AtomicU64,
    sample_rate: u32,
}

/// How many commands wait between two buffers before [`Device::send`]
/// drops one: a few seconds of any program's traffic at the rate a game
/// loop or a sequencer sends.
pub const COMMAND_QUEUE: usize = 1024;

/// The rate a silent device reports: the studio's default.
const SILENT_RATE: u32 = 48_000;

/// Frames of scratch reserved at open where the device does not say how
/// large its buffers get, and the floor where it does.
const RESERVE_FRAMES: usize = 16_384;

/// The most frames reserved at open on a device's word: past this, an
/// unusually large buffer costs one late allocation instead of memory
/// held for a size that never comes.
const MAX_RESERVE_FRAMES: usize = 65_536;

impl<C> fmt::Debug for Device<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Device")
            .field("sample_rate", &self.sample_rate)
            .field("silent", &self._stream.is_none())
            .finish_non_exhaustive()
    }
}

impl<C: Send + 'static> Device<C> {
    /// Opens the default output device and runs the mix `make` builds for
    /// the device's rate, in Hz. `make` runs on the calling thread, so it
    /// may allocate, read files and take its time.
    ///
    /// # Errors
    ///
    /// [`OutputError`] when there is no device or it refuses the stream;
    /// `make` is not called then.
    pub fn open<M>(make: impl FnOnce(u32) -> M) -> Result<Self, OutputError>
    where
        M: Mix<Command = C>,
    {
        Self::open_configured(&DeviceConfig::default(), make)
    }

    /// As [`open`](Self::open), on the device and with the buffer
    /// `config` asks for.
    ///
    /// # Errors
    ///
    /// As [`open`](Self::open), and [`OutputError::NoSuchDevice`] when
    /// no device's name contains the one asked for.
    pub fn open_configured<M>(
        config: &DeviceConfig,
        make: impl FnOnce(u32) -> M,
    ) -> Result<Self, OutputError>
    where
        M: Mix<Command = C>,
    {
        Self::try_open_configured(config, |rate| Ok::<M, OutputError>(make(rate)))
    }

    /// As [`open`](Self::open), and where there is no device or it
    /// refuses, a silent one: every command sent to it is dropped, one
    /// line on stderr says why, and the program goes on. `make` is not
    /// called then. For a program that must run anywhere (a game on a
    /// machine without sound, a test on a server) and would otherwise
    /// write this itself.
    pub fn open_or_silent<M>(make: impl FnOnce(u32) -> M) -> Self
    where
        M: Mix<Command = C>,
    {
        match Self::open(make) {
            Ok(device) => device,
            Err(err) => {
                eprintln!("sonomorph: {err}: playing nothing");
                Self::silent()
            }
        }
    }

    /// A device with no stream: commands go nowhere.
    fn silent() -> Self {
        // The receiver is dropped here: every send sees a closed queue.
        let (commands, _unread) = std::sync::mpsc::sync_channel(1);
        Self {
            _stream: None,
            commands,
            dropped: AtomicU64::new(0),
            sample_rate: SILENT_RATE,
        }
    }

    /// Whether this is the silent device [`open_or_silent`](Self::open_or_silent)
    /// gave for want of a real one.
    pub fn is_silent(&self) -> bool {
        self._stream.is_none()
    }

    /// As [`open`](Self::open), for a mix that may fail to be built (a
    /// score that does not parse): the device is found first, since the
    /// mix needs its rate, and `make`'s error comes back as it is.
    ///
    /// # Errors
    ///
    /// The device's [`OutputError`], converted, or `make`'s own.
    pub fn try_open<M, E>(make: impl FnOnce(u32) -> Result<M, E>) -> Result<Self, E>
    where
        M: Mix<Command = C>,
        E: From<OutputError>,
    {
        Self::try_open_configured(&DeviceConfig::default(), make)
    }

    /// As [`try_open`](Self::try_open), on the device and with the
    /// buffer `config` asks for.
    ///
    /// # Errors
    ///
    /// As [`try_open`](Self::try_open), and [`OutputError::NoSuchDevice`]
    /// when no device's name contains the one asked for.
    pub fn try_open_configured<M, E>(
        config: &DeviceConfig,
        make: impl FnOnce(u32) -> Result<M, E>,
    ) -> Result<Self, E>
    where
        M: Mix<Command = C>,
        E: From<OutputError>,
    {
        let host = cpal::default_host();
        let device = match &config.device {
            None => host.default_output_device().ok_or(OutputError::NoDevice)?,
            Some(wanted) => {
                let lower = wanted.to_lowercase();
                host.output_devices()
                    .map_err(|e| OutputError::Device(e.to_string()))?
                    .find(|d| {
                        d.description()
                            .is_ok_and(|d| d.name().to_lowercase().contains(&lower))
                    })
                    .ok_or_else(|| OutputError::NoSuchDevice(wanted.clone()))?
            }
        };
        let supported = device
            .default_output_config()
            .map_err(|e| OutputError::Device(e.to_string()))?;
        let mut stream_config = supported.config();
        if let Some(frames) = config.buffer_frames {
            stream_config.buffer_size = BufferSize::Fixed(frames);
        }
        let config = stream_config;
        let frames = match *supported.buffer_size() {
            SupportedBufferSize::Range { max, .. } => {
                (max as usize).clamp(RESERVE_FRAMES, MAX_RESERVE_FRAMES)
            }
            SupportedBufferSize::Unknown => RESERVE_FRAMES,
        };
        let (commands, inbox) = std::sync::mpsc::sync_channel(COMMAND_QUEUE);
        let mixer = make(config.sample_rate)?;
        let callback = Callback::new(mixer, inbox, usize::from(config.channels), frames);
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32, M>(&device, &config, callback),
            SampleFormat::I16 => build::<i16, M>(&device, &config, callback),
            SampleFormat::U16 => build::<u16, M>(&device, &config, callback),
            SampleFormat::I32 => build::<i32, M>(&device, &config, callback),
            other => return Err(OutputError::UnsupportedFormat(other.to_string()).into()),
        }?;
        stream
            .play()
            .map_err(|e| OutputError::Device(e.to_string()))?;
        Ok::<Self, E>(Self {
            _stream: Some(stream),
            commands,
            dropped: AtomicU64::new(0),
            sample_rate: config.sample_rate,
        })
    }

    /// Hands a command to the mix; it applies at the start of the next
    /// buffer. Never blocks. If the stream has died the command is
    /// dropped and the program goes on silent; if the queue is full
    /// ([`COMMAND_QUEUE`] commands sent since the last buffer) the
    /// command is dropped and counted in [`dropped`](Self::dropped).
    pub fn send(&self, command: C) {
        let _ = self.try_send(command);
    }

    /// As [`send`](Self::send), but a command the full queue refuses
    /// comes back to the caller, who may hold it for the next buffer. It
    /// is counted in [`dropped`](Self::dropped) all the same. A dead
    /// stream swallows the command and answers `Ok`, as `send` does: there
    /// is nothing to wait for.
    ///
    /// # Errors
    ///
    /// The command itself, when the queue has no room.
    pub fn try_send(&self, command: C) -> Result<(), C> {
        match self.commands.try_send(command) {
            Ok(()) | Err(TrySendError::Disconnected(_)) => Ok(()),
            Err(TrySendError::Full(command)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                Err(command)
            }
        }
    }

    /// How many commands the full queue has refused since the device was
    /// opened. Zero in any program that sends at the rate it plays; a
    /// count that grows says the program sends in bursts larger than
    /// [`COMMAND_QUEUE`], or sends to a stream that has stopped draining.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// The device's rate, in Hz: the rate the mix was built for. A silent
    /// device reports 48,000.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
}

fn build<T, M>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut callback: Callback<M>,
) -> Result<cpal::Stream, OutputError>
where
    T: SizedSample + FromSample<f32>,
    M: Mix,
{
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| callback.run(data),
            |err| eprintln!("sonomorph: stream error: {err}"),
            None,
        )
        .map_err(|e| OutputError::Device(e.to_string()))
}

/// The callback's work, with no device around it: drain the queue, render,
/// convert. It is public only so that `tests/no_alloc.rs` can run the
/// audio thread's step under a counting allocator; it is not part of the
/// crate's API and may change without notice.
#[doc(hidden)]
pub struct Callback<M: Mix> {
    mix: M,
    inbox: Receiver<M::Command>,
    scratch: Vec<f32>,
    channels: usize,
}

impl<M: Mix> Callback<M> {
    /// Reserves scratch for `frames` of `channels` before the stream
    /// starts, so the first buffer allocates nothing.
    #[doc(hidden)]
    pub fn new(mix: M, inbox: Receiver<M::Command>, channels: usize, frames: usize) -> Self {
        Self {
            mix,
            inbox,
            scratch: vec![0.0; frames * channels],
            channels,
        }
    }

    /// One buffer: every command sent since the last, then the render,
    /// then the conversion into the device's format. Allocates only if
    /// `data` is larger than what `new` reserved, which the device's
    /// reported range should rule out.
    #[doc(hidden)]
    pub fn run<T: SizedSample + FromSample<f32>>(&mut self, data: &mut [T]) {
        while let Ok(command) = self.inbox.try_recv() {
            self.mix.apply(command);
        }
        if self.scratch.len() < data.len() {
            self.scratch.resize(data.len(), 0.0);
        }
        let scratch = &mut self.scratch[..data.len()];
        self.mix.render(scratch, self.channels);
        for (out, &s) in data.iter_mut().zip(scratch.iter()) {
            *out = T::from_sample(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detached(queue: usize) -> (Device<u32>, Receiver<u32>) {
        let (commands, inbox) = std::sync::mpsc::sync_channel(queue);
        let device = Device {
            _stream: None,
            commands,
            dropped: AtomicU64::new(0),
            sample_rate: SILENT_RATE,
        };
        (device, inbox)
    }

    #[test]
    fn a_full_queue_refuses_and_counts_without_blocking() {
        let (device, inbox) = detached(2);
        device.send(1);
        device.send(2);
        device.send(3);
        assert_eq!(device.dropped(), 1, "the third found no room");
        assert_eq!(
            device.try_send(4),
            Err(4),
            "the caller keeps a refused command"
        );
        assert_eq!(device.dropped(), 2);
        assert_eq!(inbox.try_recv(), Ok(1));
        assert_eq!(device.try_send(4), Ok(()), "a drained place takes the next");
        assert_eq!(inbox.try_recv(), Ok(2));
        assert_eq!(inbox.try_recv(), Ok(4));
        assert_eq!(device.dropped(), 2, "a delivered command is not counted");
    }

    #[test]
    fn a_dead_stream_swallows_commands_without_counting_them() {
        let (device, inbox) = detached(2);
        drop(inbox);
        device.send(1);
        assert_eq!(device.try_send(2), Ok(()));
        assert_eq!(device.dropped(), 0, "nothing was refused for want of room");
    }

    #[test]
    fn the_silent_device_takes_commands_and_counts_none() {
        let device = Device::<u32>::silent();
        for i in 0..(COMMAND_QUEUE as u32 + 8) {
            device.send(i);
        }
        assert!(device.is_silent());
        assert_eq!(device.dropped(), 0);
    }
}
