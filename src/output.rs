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
use std::sync::mpsc::{Receiver, Sender};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

/// Why the device could not be opened. A program should carry on silent.
#[derive(Debug)]
pub enum OutputError {
    /// The host has no output device (a headless machine).
    NoDevice,
    /// The device's sample format is one the mixer does not write.
    UnsupportedFormat(String),
    /// The device refused: its configuration, the stream or playback.
    Device(String),
}

impl fmt::Display for OutputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDevice => f.write_str("no audio output device"),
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

/// An open stream and the way to its mix: the default output device,
/// playing until this is dropped.
pub struct Device<C> {
    // Dropping the stream stops the sound; it lives as long as `Device`.
    // `None`: a silent device ([`Device::open_or_silent`]).
    _stream: Option<cpal::Stream>,
    commands: Sender<C>,
    sample_rate: u32,
}

/// The rate a silent device reports: the studio's default.
const SILENT_RATE: u32 = 48_000;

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
        Self::try_open(|rate| Ok::<M, OutputError>(make(rate)))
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
        let (commands, _unread) = std::sync::mpsc::channel();
        Self {
            _stream: None,
            commands,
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
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or(OutputError::NoDevice)?;
        let supported = device
            .default_output_config()
            .map_err(|e| OutputError::Device(e.to_string()))?;
        let config = supported.config();
        let (commands, inbox) = std::sync::mpsc::channel();
        let mixer = make(config.sample_rate)?;
        let channels = usize::from(config.channels);
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32, M>(&device, &config, mixer, inbox, channels),
            SampleFormat::I16 => build::<i16, M>(&device, &config, mixer, inbox, channels),
            SampleFormat::U16 => build::<u16, M>(&device, &config, mixer, inbox, channels),
            SampleFormat::I32 => build::<i32, M>(&device, &config, mixer, inbox, channels),
            other => return Err(OutputError::UnsupportedFormat(other.to_string()).into()),
        }?;
        stream
            .play()
            .map_err(|e| OutputError::Device(e.to_string()))?;
        Ok::<Self, E>(Self {
            _stream: Some(stream),
            commands,
            sample_rate: config.sample_rate,
        })
    }

    /// Hands a command to the mix; it applies at the start of the next
    /// buffer. Never blocks. If the stream has died the command is
    /// dropped and the program goes on silent.
    pub fn send(&self, command: C) {
        let _ = self.commands.send(command);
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
    mut mixer: M,
    inbox: Receiver<M::Command>,
    channels: usize,
) -> Result<cpal::Stream, OutputError>
where
    T: SizedSample + FromSample<f32>,
    M: Mix,
{
    let mut scratch: Vec<f32> = Vec::new();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                while let Ok(command) = inbox.try_recv() {
                    mixer.apply(command);
                }
                // Grows once to the device's buffer size, then never again.
                scratch.resize(data.len(), 0.0);
                mixer.render(&mut scratch, channels);
                for (out, &s) in data.iter_mut().zip(&scratch) {
                    *out = T::from_sample(s);
                }
            },
            |err| eprintln!("sonomorph: stream error: {err}"),
            None,
        )
        .map_err(|e| OutputError::Device(e.to_string()))
}
