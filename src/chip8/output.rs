//! The chip8 mixer on the default audio device (`output` feature).

use crate::output::{Device, DeviceConfig, Mix, OutputError};

use super::mixer::{Command, Mixer, MixerConfig, Sound};

impl<S: Sound> Mix for Mixer<S> {
    type Command = Command<S>;

    fn apply(&mut self, command: Command<S>) {
        Mixer::apply(self, command);
    }

    fn render(&mut self, out: &mut [f32], channels: usize) {
        Mixer::render(self, out, channels);
    }
}

/// A [`Mixer`] playing on the default output device until dropped. Its
/// callback never waits on the program: commands reach it over a channel.
pub struct Output<S: Sound> {
    device: Device<Command<S>>,
}

impl<S: Sound> Output<S> {
    /// Opens the default output device with a mixer of the default
    /// [`MixerConfig`].
    ///
    /// # Errors
    ///
    /// [`OutputError`] when there is no device or it refuses the stream.
    pub fn open() -> Result<Self, OutputError> {
        Self::open_with(MixerConfig::default())
    }

    /// Opens the default output device with a mixer of `config`.
    ///
    /// # Errors
    ///
    /// [`OutputError`] when there is no device or it refuses the stream.
    pub fn open_with(config: MixerConfig) -> Result<Self, OutputError> {
        Self::open_on(config, &DeviceConfig::default())
    }

    /// As [`open_with`](Self::open_with), on the device and with the
    /// buffer `device` asks for.
    ///
    /// # Errors
    ///
    /// As [`open_with`](Self::open_with), and
    /// [`OutputError::NoSuchDevice`] when no device's name contains the
    /// one asked for.
    pub fn open_on(config: MixerConfig, device: &DeviceConfig) -> Result<Self, OutputError> {
        let device = Device::open_configured(device, |rate| Mixer::with_config(config, rate))?;
        Ok(Self { device })
    }

    /// As [`open_with`](Self::open_with), and where there is no device or
    /// it refuses, a silent output: every command is accepted and
    /// dropped, one line on stderr says why, and the program goes on
    /// ([`Device::open_or_silent`]).
    pub fn open_or_silent(config: MixerConfig) -> Self {
        let device = Device::open_or_silent(|rate| Mixer::with_config(config, rate));
        Self { device }
    }

    /// Whether this output is the silent one
    /// [`open_or_silent`](Self::open_or_silent) gave for want of a device.
    pub fn is_silent(&self) -> bool {
        self.device.is_silent()
    }

    /// Hands a command to the mixer; it applies at the start of the next
    /// buffer. Never blocks. If the stream has died the command is dropped
    /// and the program goes on silent.
    pub fn send(&self, command: Command<S>) {
        self.device.send(command);
    }

    /// The device's rate, in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.device.sample_rate()
    }
}
