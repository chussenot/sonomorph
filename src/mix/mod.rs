//! What both mixers share: the commands a program sends, the configuration
//! a mixer runs with, and the pan law. Crate-private; each engine
//! re-exports these at its own path ([`chip8::Command`](crate::chip8::Command),
//! [`advanced::Command`](crate::advanced::Command), and so on), so a
//! program names them where it uses them.
//!
//! The mixers themselves ([`chip8::Mixer`](crate::chip8::Mixer) over mu-law,
//! [`advanced::Mixer`](crate::advanced::Mixer) over mu-law and QOA) stay
//! with their engines: they differ in what they read, not in what they are
//! asked. What they are asked runs once, in [`engine`], over the sources
//! each engine supplies.

pub(crate) mod engine;

use crate::chip8::mulaw;

/// What a program asks the mixer to do.
///
/// Deliberately exhaustive: BRYX matches every variant to retag a cue
/// with its soundtrack, and wants the compiler to say so when one is
/// added, as it did for `Volume`. A new variant is a migration line in
/// the CHANGELOG (see `docs/compatibility.md`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command<S> {
    /// A one-shot sound.
    Play {
        /// The sound.
        sound: S,
        /// Its level, 1 as rendered.
        gain: f32,
        /// Its stereo position, -1 (left) to 1 (right).
        pan: f32,
        /// Its playback rate, 1 as rendered; 2 is an octave up and twice as
        /// short.
        pitch: f32,
        /// Above 0, the music is lowered for that many seconds: a stinger.
        duck: f32,
    },
    /// Switch the music to this loop, or to silence, crossfading. Asking
    /// for the track already playing changes nothing.
    Music(Option<S>),
    /// The music's level from the program's state: 1 in play, lower in a pause.
    MusicLevel(f32),
    /// The player's sound setting: effects on or off, music on or off.
    Enable {
        /// Whether effects and stingers sound. Turning them off silences
        /// the ones playing.
        effects: bool,
        /// Whether music sounds. It fades rather than stopping.
        music: bool,
    },
    /// Fade out, in a moment, the sounds that hold the music: a stinger the
    /// player has already moved past.
    CutHeld,
    /// The overall level, 1 as mixed: the player's volume setting. It
    /// scales everything sounding, the effects already playing included,
    /// before the soft limiter, and gets there over a moment, so a slider
    /// does not step. Clamped to 0..1.
    Volume(f32),
}

/// How a mixer sounds. The defaults are the levels BRYX was mixed at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MixerConfig {
    /// The rate every mu-law sound ([`chip8::Sound::pcm`](crate::chip8::Sound::pcm),
    /// [`advanced::Clip::MuLaw`](crate::advanced::Clip::MuLaw)) was rendered
    /// at, in Hz.
    pub sample_rate: f32,
    /// Voices that can sound at once; past this the oldest is stolen.
    pub voices: usize,
    /// The music's level under the effects.
    pub music_gain: f32,
    /// The music's level, relative, while a stinger plays.
    pub duck_level: f32,
    /// How long one music loop takes to crossfade into the next, and to
    /// fade in or out, in seconds.
    pub crossfade_secs: f32,
    /// How fast ducking releases once the stinger is done, in seconds.
    pub duck_release_secs: f32,
    /// Overall level, into the soft limiter (`tanh`).
    pub master: f32,
    /// How quickly [`Command::CutHeld`] silences a held sound: fast, but
    /// not a click. In seconds.
    pub cut_secs: f32,
}

impl Default for MixerConfig {
    fn default() -> Self {
        Self {
            sample_rate: 22_050.0,
            voices: 32,
            music_gain: 0.52,
            duck_level: 0.25,
            crossfade_secs: 1.2,
            duck_release_secs: 0.5,
            master: 1.5,
            cut_secs: 0.08,
        }
    }
}

/// Equal-power stereo gains for a pan in -1..1: a sound keeps its loudness
/// as it moves across the field.
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    (angle.cos(), angle.sin())
}

/// Linear interpolation into mu-law `data` (read in place) at fractional
/// position `pos`. Past the end is silence.
pub(crate) fn sample_at(data: &[u8], pos: f64) -> f32 {
    let i = pos as usize;
    let frac = (pos - i as f64) as f32;
    let a = data.get(i).map_or(0.0, |&b| mulaw::sample(b));
    let b = data.get(i + 1).map_or(0.0, |&b| mulaw::sample(b));
    a + (b - a) * frac
}
