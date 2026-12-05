//! A live studio on the default audio device (`render-advanced` and
//! `output` features together): the instrument, sounding.

use std::fmt;
use std::path::Path;

use crate::output::{Device, DeviceConfig, Mix, OutputError};

use super::live::{live, LiveControl, LiveEvent, LivePlayer, LiveTap, QueueFull};
use super::render::{RenderError, LIBRARY};
use super::studio::{Studio, Target, TargetKind};

impl Mix for LivePlayer {
    /// Nothing reaches a player through the device's own channel: events
    /// come over the player's bounded queue, and are taken before every
    /// block instead of once a buffer.
    type Command = ();

    fn apply(&mut self, (): ()) {}

    fn render(&mut self, out: &mut [f32], channels: usize) {
        LivePlayer::render(self, out, channels);
    }
}

/// Why a rig is not playing.
///
/// Open to growth: a minor release may add a variant, so a `match` on it
/// needs a wildcard arm (see `docs/compatibility.md`).
#[derive(Debug)]
#[non_exhaustive]
pub enum LiveOutputError {
    /// There is no device, or it refused. A program can carry on silent,
    /// or render the rig itself with [`live`].
    Output(OutputError),
    /// The device is there; the score did not open.
    Score(RenderError),
}

impl fmt::Display for LiveOutputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Output(err) => err.fmt(f),
            Self::Score(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for LiveOutputError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Output(err) => Some(err),
            Self::Score(err) => Some(err),
        }
    }
}

impl From<OutputError> for LiveOutputError {
    fn from(err: OutputError) -> Self {
        Self::Output(err)
    }
}

/// A score opened as a rig ([`Studio::open_live`]) and playing on the
/// default output device until dropped.
///
/// The studio runs at the device's rate, inside its callback; events
/// reach it over a bounded queue and start within a block (under a
/// millisecond) of the callback that takes them.
///
/// ```no_run
/// use sonomorph::advanced::{LiveEvent, LiveOutput, Param, Target, TargetKind};
///
/// let rig = LiveOutput::open("rig.score", 1024)?;
/// let bass = rig.find(TargetKind::Instrument, "band_bass").expect("in the rig");
/// let Target::Instrument(bass_index) = bass else { unreachable!() };
/// rig.send(LiveEvent::NoteOn { instrument: bass_index, pitch: 33.0, velocity: 110 })?;
/// rig.send(LiveEvent::Set { target: bass, param: Param::Cutoff, value: 1.5 })?;
/// std::thread::sleep(std::time::Duration::from_secs(1));
/// rig.send(LiveEvent::NoteOff { instrument: bass_index, pitch: 33.0 })?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct LiveOutput {
    device: Device<()>,
    control: LiveControl,
    /// Instruments, buses, aux returns: the studio itself is in the callback.
    names: [Vec<String>; 3],
    lead_in: usize,
}

impl LiveOutput {
    /// Opens the default output device and plays the rig at `path` on it,
    /// with this crate's instrument library and a queue of `capacity`
    /// events.
    ///
    /// Opening decodes the rig's samples: a moment for an orchestra.
    ///
    /// # Errors
    ///
    /// [`LiveOutputError::Output`] when there is no device or it refuses
    /// the stream (found first: the rig is opened at the device's rate);
    /// [`LiveOutputError::Score`] when the score does not open.
    pub fn open(path: impl AsRef<Path>, capacity: usize) -> Result<Self, LiveOutputError> {
        Self::open_with(path, capacity, Some(Path::new(LIBRARY)))
    }

    /// As [`open`](Self::open), with `library` the directory `@library/`
    /// paths resolve against (`None`: no library).
    ///
    /// # Errors
    ///
    /// As [`open`](Self::open).
    pub fn open_with(
        path: impl AsRef<Path>,
        capacity: usize,
        library: Option<&Path>,
    ) -> Result<Self, LiveOutputError> {
        let config = DeviceConfig::default();
        Self::open_inner(path.as_ref(), capacity, library, None, &config).map(|(output, _)| output)
    }

    /// As [`open`](Self::open), on the device and with the buffer
    /// `config` asks for: a wired interface over the Bluetooth default,
    /// a small buffer for a played instrument.
    ///
    /// # Errors
    ///
    /// As [`open`](Self::open), and [`OutputError::NoSuchDevice`] (in
    /// [`LiveOutputError::Output`]) when no device's name contains the
    /// one asked for.
    pub fn open_on(
        path: impl AsRef<Path>,
        capacity: usize,
        config: &DeviceConfig,
    ) -> Result<Self, LiveOutputError> {
        let library = Some(Path::new(LIBRARY));
        Self::open_inner(path.as_ref(), capacity, library, None, config).map(|(output, _)| output)
    }

    /// As [`open`](Self::open), and a [`LiveTap`] that receives everything
    /// the studio renders, through a queue of `tap_blocks` blocks: to
    /// record what is played. The tap has what the studio produced; what
    /// the device then did with it (an underrun) is not in it.
    ///
    /// # Errors
    ///
    /// As [`open`](Self::open).
    pub fn open_tapped(
        path: impl AsRef<Path>,
        capacity: usize,
        tap_blocks: usize,
    ) -> Result<(Self, LiveTap), LiveOutputError> {
        Self::open_tapped_on(path, capacity, tap_blocks, &DeviceConfig::default())
    }

    /// As [`open_tapped`](Self::open_tapped), on the device and with the
    /// buffer `config` asks for ([`open_on`](Self::open_on)).
    ///
    /// # Errors
    ///
    /// As [`open_on`](Self::open_on).
    pub fn open_tapped_on(
        path: impl AsRef<Path>,
        capacity: usize,
        tap_blocks: usize,
        config: &DeviceConfig,
    ) -> Result<(Self, LiveTap), LiveOutputError> {
        let library = Some(Path::new(LIBRARY));
        let (output, tap) =
            Self::open_inner(path.as_ref(), capacity, library, Some(tap_blocks), config)?;
        Ok((output, tap.expect("a tap was asked for")))
    }

    fn open_inner(
        path: &Path,
        capacity: usize,
        library: Option<&Path>,
        tap_blocks: Option<usize>,
        config: &DeviceConfig,
    ) -> Result<(Self, Option<LiveTap>), LiveOutputError> {
        let mut opened = None;
        let device = Device::try_open_configured(config, |rate| {
            let studio = Studio::open_live_with(path, Some(rate), library)
                .map_err(LiveOutputError::Score)?;
            let names = [
                studio.names(TargetKind::Instrument),
                studio.names(TargetKind::Bus),
                studio.names(TargetKind::Aux),
            ];
            let lead_in = studio.lead_in();
            let (control, mut player) = live(studio, capacity);
            let tap = tap_blocks.map(|blocks| player.tap(blocks));
            opened = Some((control, names, lead_in, tap));
            Ok::<LivePlayer, LiveOutputError>(player)
        })?;
        let (control, names, lead_in, tap) = opened.expect("the device built its player");
        Ok((
            Self {
                device,
                control,
                names,
                lead_in,
            },
            tap,
        ))
    }

    /// Hands an event to the studio. Never blocks.
    ///
    /// # Errors
    ///
    /// [`QueueFull`] when the queue has no room: the event is not
    /// delivered.
    pub fn send(&self, event: LiveEvent) -> Result<(), QueueFull> {
        self.control.send(event)
    }

    /// A handle to send events with from another thread (a MIDI
    /// callback, a sequencer's clock).
    pub fn control(&self) -> LiveControl {
        self.control.clone()
    }

    /// The names of the rig's instruments, buses or aux returns, in order.
    pub fn names(&self, kind: TargetKind) -> &[String] {
        &self.names[kind as usize]
    }

    /// The instrument, bus or aux return of that name.
    pub fn find(&self, kind: TargetKind, name: &str) -> Option<Target> {
        kind.find(self.names(kind), name)
    }

    /// The device's rate, in Hz: the rate the studio runs at.
    pub fn sample_rate(&self) -> u32 {
        self.device.sample_rate()
    }

    /// The studio's own delay, in frames at the device's rate: its master
    /// limiter's lookahead, 5 ms where the rig has one. The device's buffer
    /// adds to it.
    pub fn latency_frames(&self) -> usize {
        self.lead_in
    }
}
