//! The mixer: runs inside the audio callback, so it allocates nothing per
//! sample and blocks on nothing. It plays three kinds of sound:
//!
//! - **effects**: one-shot voices with a gain, a stereo position and a
//!   pitch (a playback rate, so one rendered note plays a whole scale);
//! - **stingers**: effects that also *duck* the music while they play;
//! - **music**: one looping track at a time, crossfaded on change. A new
//!   track waits for the sounds that hold the music ([`Sound::holds_music`]):
//!   it starts when the fanfare has finished, never under it.
//!
//! Past [`MixerConfig::voices`], a new sound steals the lowest-ranked
//! voice ([`Sound::priority`], a sound that holds the music ranking above
//! any that does not), the oldest among equals. [`Command::Volume`] scales
//! the whole mix, before the soft limiter.
//!
//! It is pure arithmetic over embedded mu-law bytes, tested without a
//! device; [`Output`](super::Output) only feeds it buffers.

use std::marker::PhantomData;

use crate::mix::engine::{self, Backend, Looping, OneShot, Rates};
use crate::mix::sample_at;

pub use crate::mix::{pan_gains, Command, MixerConfig};

/// A sound the mixer can play: a handle to embedded samples.
///
/// A program implements this on its own sound enum, so commands name sounds
/// the way the program does and the mixer never looks anything up by name.
///
/// ```
/// use sonomorph::chip8::Sound;
///
/// #[derive(Clone, Copy, PartialEq)]
/// enum Cue {
///     Jump,
///     Fanfare,
/// }
///
/// impl Sound for Cue {
///     fn pcm(self) -> &'static [u8] {
///         match self {
///             // In a program: include_bytes! of what a build script rendered.
///             Cue::Jump => &[0xFF, 0x80, 0x00, 0x80, 0xFF],
///             Cue::Fanfare => &[0xFF; 4],
///         }
///     }
///
///     fn holds_music(self) -> bool {
///         self == Cue::Fanfare
///     }
/// }
/// ```
pub trait Sound: Copy + PartialEq + Send + 'static {
    /// The sound's samples: mono, 8-bit mu-law ([`mulaw`](super::mulaw)), at the
    /// mixer's [`MixerConfig::sample_rate`]. Read in place, never copied.
    fn pcm(self) -> &'static [u8];

    /// Whether a music change waits until this sound has finished: a
    /// fanfare that ends a level, a sound that starts play. `false` unless
    /// overridden.
    fn holds_music(self) -> bool {
        false
    }

    /// How this sound ranks when every voice is taken: the mixer steals
    /// the lowest-ranked voice, the oldest among equals, and never one
    /// that holds the music while another can go. A sound outranked by
    /// every voice is not played. 0 unless overridden.
    fn priority(self) -> u8 {
        0
    }
}

/// The chip8 engine's sources for the shared mixer: mu-law bytes, read
/// in place.
struct Chip8<S>(PhantomData<S>);

/// An effect: mu-law read at `step` samples per output frame.
struct Voice {
    data: &'static [u8],
    pos: f64,
    step: f64,
}

impl OneShot for Voice {
    fn next(&mut self) -> (f32, f32) {
        let s = sample_at(self.data, self.pos);
        self.pos += self.step;
        (s, s)
    }

    fn finished(&self) -> bool {
        self.pos >= self.data.len() as f64
    }
}

/// A music loop: mu-law read at the rate ratio, wrapping at the end.
pub(crate) struct Loop {
    data: &'static [u8],
    pub(crate) pos: f64,
    step: f64,
}

impl Looping for Loop {
    fn next(&mut self) -> (f32, f32) {
        if self.data.is_empty() {
            return (0.0, 0.0);
        }
        let s = sample_at(self.data, self.pos);
        self.pos += self.step;
        if self.pos >= self.data.len() as f64 {
            self.pos -= self.data.len() as f64;
        }
        (s, s)
    }
}

impl<S: Sound> Backend for Chip8<S> {
    type Sound = S;
    type OneShot = Voice;
    type Looping = Loop;

    fn one_shot(sound: S, pitch: f64, rates: &Rates) -> Option<Voice> {
        Some(Voice {
            data: sound.pcm(),
            pos: 0.0,
            step: rates.rate_ratio * pitch,
        })
    }

    fn looping(sound: S, rates: &Rates) -> Loop {
        Loop {
            data: sound.pcm(),
            pos: 0.0,
            step: rates.rate_ratio,
        }
    }

    fn holds_music(sound: S) -> bool {
        sound.holds_music()
    }

    fn priority(sound: S) -> u8 {
        sound.priority()
    }

    /// A linear crossfade.
    fn crossfade(sample: f32, level: f32, music_gain: f32) -> f32 {
        sample * level * music_gain
    }
}

/// Effects, stingers and one music loop, mixed into a stereo stream.
///
/// Feed it [`Command`]s with [`apply`](Self::apply) and pull samples with
/// [`render`](Self::render). Neither allocates after construction.
pub struct Mixer<S: Sound>(engine::Mixer<Chip8<S>>);

impl<S: Sound> Mixer<S> {
    /// A mixer with the default [`MixerConfig`], writing at `output_rate`
    /// Hz (the device's rate).
    pub fn new(output_rate: u32) -> Self {
        Self::with_config(MixerConfig::default(), output_rate)
    }

    /// A mixer with `config`, writing at `output_rate` Hz.
    pub fn with_config(config: MixerConfig, output_rate: u32) -> Self {
        Self(engine::Mixer::with_config(config, output_rate))
    }

    /// The configuration this mixer runs with.
    pub fn config(&self) -> &MixerConfig {
        self.0.config()
    }

    /// Carries out one command.
    pub fn apply(&mut self, command: Command<S>) {
        self.0.apply(command);
    }

    /// Fills `out` (interleaved, `channels` per frame) with the mix. One
    /// channel gets both sides summed; past two, the rest are silent.
    pub fn render(&mut self, out: &mut [f32], channels: usize) {
        self.0.render(out, channels);
    }

    /// Voices sounding now (effects and stingers).
    pub fn voice_count(&self) -> usize {
        self.0.voice_count()
    }

    /// The loop the music is heading to: the one playing or fading in.
    pub fn music_track(&self) -> Option<S> {
        self.0.music_track()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chip8::mulaw;
    use std::sync::OnceLock;

    const RATE: u32 = 22_050;

    /// Test sounds: synthetic tones, mu-law encoded once.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Tone {
        /// 0.2 s, an effect.
        Blip,
        /// 1.5 s, holds the music.
        Fanfare,
        /// 2 s loops.
        LoopA,
        LoopB,
    }

    fn tone(secs: f32, hz: f32) -> &'static [u8] {
        let n = (secs * RATE as f32) as usize;
        let samples: Vec<u8> = (0..n)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let s = (t * hz * std::f32::consts::TAU).sin() * 0.8;
                mulaw::encode((s * 32_767.0) as i16)
            })
            .collect();
        Box::leak(samples.into_boxed_slice())
    }

    impl Sound for Tone {
        fn pcm(self) -> &'static [u8] {
            static BANK: OnceLock<[&'static [u8]; 4]> = OnceLock::new();
            let bank = BANK.get_or_init(|| {
                [
                    tone(0.2, 880.0),
                    tone(1.5, 440.0),
                    tone(2.0, 220.0),
                    tone(2.0, 330.0),
                ]
            });
            bank[self as usize]
        }

        fn holds_music(self) -> bool {
            self == Tone::Fanfare
        }

        fn priority(self) -> u8 {
            u8::from(self == Tone::LoopB)
        }
    }

    fn play(sound: Tone) -> Command<Tone> {
        Command::Play {
            sound,
            gain: 1.0,
            pan: 0.0,
            pitch: 1.0,
            duck: 0.0,
        }
    }

    #[test]
    fn equal_power_pan_keeps_loudness() {
        for pan in [-1.0, -0.5, 0.0, 0.3, 1.0] {
            let (l, r) = pan_gains(pan);
            assert!((l * l + r * r - 1.0).abs() < 1e-5, "pan {pan}");
        }
        let (l, r) = pan_gains(-1.0);
        assert!(l > 0.99 && r < 0.01, "hard left");
    }

    #[test]
    fn interpolation_reads_between_samples() {
        let data = [mulaw::SILENCE, 0x80]; // silence, then full scale
        assert!(mulaw::sample(0x80) > 0.97);
        assert!((sample_at(&data, 0.5) - mulaw::sample(0x80) / 2.0).abs() < 1e-6);
        assert_eq!(sample_at(&data, 5.0), 0.0, "past the end is silence");
    }

    #[test]
    fn an_effect_plays_through_and_frees_its_voice() {
        let mut mixer = Mixer::new(44_100);
        mixer.apply(play(Tone::Blip));
        assert_eq!(mixer.voice_count(), 1);
        let mut out = vec![0.0f32; 2 * 4_096];
        mixer.render(&mut out, 2);
        assert!(out.iter().any(|s| s.abs() > 0.05), "audible");
        assert!(out.iter().all(|s| s.abs() <= 1.0), "limited");
        for _ in 0..40 {
            mixer.render(&mut out, 2);
        }
        assert_eq!(mixer.voice_count(), 0, "a finished voice is freed");
    }

    #[test]
    fn a_doubled_pitch_finishes_in_half_the_time() {
        let frames_until_silent = |pitch: f32| {
            let mut mixer = Mixer::new(RATE);
            mixer.apply(Command::Play {
                sound: Tone::Blip,
                gain: 1.0,
                pan: 0.0,
                pitch,
                duck: 0.0,
            });
            let mut frames = 0;
            let mut out = [0.0f32; 2 * 64];
            while mixer.voice_count() > 0 {
                mixer.render(&mut out, 2);
                frames += 64;
            }
            frames
        };
        let normal = frames_until_silent(1.0) as f32;
        let double = frames_until_silent(2.0) as f32;
        assert!((double / normal - 0.5).abs() < 0.05, "{double} vs {normal}");
    }

    #[test]
    fn voices_are_capped_by_stealing_the_oldest() {
        let config = MixerConfig::default();
        let mut mixer = Mixer::new(44_100);
        for _ in 0..(config.voices + 10) {
            mixer.apply(play(Tone::Blip));
        }
        assert_eq!(mixer.voice_count(), config.voices);
    }

    #[test]
    fn a_full_mixer_steals_the_lowest_rank_and_keeps_what_holds_the_music() {
        let config = MixerConfig {
            voices: 2,
            ..MixerConfig::default()
        };
        let mut mixer = Mixer::with_config(config, RATE);
        // The oldest voice holds the music; the plain one after it goes.
        mixer.apply(play(Tone::Fanfare));
        mixer.apply(play(Tone::Blip));
        mixer.apply(play(Tone::LoopA));
        assert_eq!(mixer.0.ranks(), [(true, 0), (false, 0)]);
        // A ranked sound (LoopB, priority 1) takes the plain one's voice.
        mixer.apply(play(Tone::LoopB));
        assert_eq!(mixer.0.ranks(), [(true, 0), (false, 1)]);
        // A plain sound is outranked by both: it is not played.
        mixer.apply(play(Tone::Blip));
        assert_eq!(mixer.0.ranks(), [(true, 0), (false, 1)]);
        // Another that holds the music outranks the ranked one.
        mixer.apply(play(Tone::Fanfare));
        assert_eq!(mixer.0.ranks(), [(true, 0), (true, 0)]);
        // Equals: the oldest goes.
        mixer.apply(play(Tone::Fanfare));
        assert_eq!(mixer.0.ranks(), [(true, 0), (true, 0)]);
        assert_eq!(mixer.voice_count(), 2);
    }

    #[test]
    fn the_volume_scales_everything_sounding_and_eases_there() {
        let mut mixer = Mixer::new(RATE);
        // A loop, so it sounds for as long as the test needs; quiet
        // enough that the soft limiter is linear.
        mixer.apply(Command::Music(Some(Tone::LoopA)));
        mixer.apply(Command::MusicLevel(0.1));
        let mut out = vec![0.0f32; 2 * 2_048];
        let level =
            |out: &[f32]| (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt();
        let settle = |mixer: &mut Mixer<Tone>, out: &mut [f32]| {
            for _ in 0..16 {
                mixer.render(out, 2);
            }
        };
        settle(&mut mixer, &mut out);
        let full = level(&out);
        assert!(full > 0.01, "audible: {full}");
        // Halved: not at once, and then exactly.
        mixer.apply(Command::Volume(0.5));
        mixer.render(&mut out, 2);
        let during = level(&out);
        assert!(
            during < full && during > full * 0.5,
            "eases: {during} of {full}"
        );
        settle(&mut mixer, &mut out);
        let half = level(&out);
        assert!((half / full - 0.5).abs() < 0.02, "half: {half} of {full}");
        // Off, and clamped.
        mixer.apply(Command::Volume(-1.0));
        settle(&mut mixer, &mut out);
        assert!(level(&out) < full * 0.01, "silent: {}", level(&out));
        mixer.apply(Command::Volume(5.0));
        settle(&mut mixer, &mut out);
        assert!(
            (level(&out) / full - 1.0).abs() < 0.02,
            "back to 1, not 5: {} of {full}",
            level(&out)
        );
    }

    #[test]
    fn music_switches_by_crossfade_and_a_repeat_request_is_ignored() {
        let mut mixer = Mixer::new(RATE);
        mixer.apply(Command::Music(Some(Tone::LoopA)));
        mixer.apply(Command::Music(Some(Tone::LoopA)));
        assert_eq!(mixer.0.music.len(), 1, "same track: no restart");
        let mut out = vec![0.0f32; 2 * RATE as usize];
        mixer.render(&mut out, 2);
        mixer.apply(Command::Music(Some(Tone::LoopB)));
        assert_eq!(mixer.music_track(), Some(Tone::LoopB));
        assert_eq!(mixer.0.music.len(), 2, "the old loop fades out");
        mixer.render(&mut out, 2);
        mixer.render(&mut out, 2);
        assert_eq!(mixer.0.music.len(), 1, "and is gone after the crossfade");
        mixer.apply(Command::Music(None));
        assert_eq!(mixer.music_track(), None);
    }

    #[test]
    fn a_loop_wraps_without_stopping() {
        let mut mixer = Mixer::new(RATE);
        mixer.apply(Command::Music(Some(Tone::LoopA)));
        let mut out = vec![0.0f32; 2 * RATE as usize];
        for _ in 0..5 {
            mixer.render(&mut out, 2);
        }
        assert_eq!(mixer.music_track(), Some(Tone::LoopA), "still playing");
        assert!(out.iter().any(|s| s.abs() > 0.05), "and still sounding");
    }

    #[test]
    fn new_music_waits_for_the_fanfare_to_finish() {
        let mut mixer = Mixer::new(RATE);
        mixer.apply(Command::Music(Some(Tone::LoopA)));
        let mut out = vec![0.0f32; 2 * 2_205];
        mixer.render(&mut out, 2);
        mixer.apply(Command::Play {
            sound: Tone::Fanfare,
            gain: 1.0,
            pan: 0.0,
            pitch: 1.0,
            duck: 2.7,
        });
        mixer.apply(Command::Music(Some(Tone::LoopB)));
        assert_eq!(
            mixer.music_track(),
            None,
            "the old track fades, the new one waits"
        );
        let fanfare = Tone::Fanfare.pcm().len() as f64 / f64::from(RATE);
        let mut played = 0.0;
        while mixer.music_track().is_none() {
            mixer.render(&mut out, 2);
            played += 0.1;
            assert!(played < fanfare + 0.5, "the music never came back");
        }
        assert!(
            played + 0.1 >= fanfare,
            "started {played:.1}s in, under a {fanfare:.1}s fanfare"
        );
        assert_eq!(mixer.music_track(), Some(Tone::LoopB));
        assert!(
            mixer.0.music[0].source.pos < 2.0 * 2_205.0,
            "and from its start"
        );
    }

    #[test]
    fn a_stinger_ducks_the_music_then_lets_it_back() {
        let level = |out: &[f32]| out.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        let mut mixer = Mixer::new(RATE);
        mixer.apply(Command::Music(Some(Tone::LoopA)));
        let mut out = vec![0.0f32; 2 * RATE as usize];
        mixer.render(&mut out, 2);
        mixer.render(&mut out, 2);
        let open = level(&out);
        // A silent stinger: only the duck is heard.
        mixer.apply(Command::Play {
            sound: Tone::Blip,
            gain: 0.0,
            pan: 0.0,
            pitch: 1.0,
            duck: 1.0,
        });
        let mut short = vec![0.0f32; 2 * 2_205];
        mixer.render(&mut short, 2);
        mixer.render(&mut short, 2);
        let ducked = level(&short);
        assert!(ducked < 0.5 * open, "ducked {ducked:.2} of {open:.2}");
        mixer.render(&mut out, 2);
        mixer.render(&mut out, 2);
        assert!(level(&out) > 0.9 * open, "released");
    }

    #[test]
    fn cutting_held_sounds_fades_them_out_and_frees_the_music() {
        let mut mixer = Mixer::new(RATE);
        mixer.apply(play(Tone::Fanfare));
        mixer.apply(play(Tone::Blip));
        mixer.apply(Command::Music(Some(Tone::LoopA)));
        assert_eq!(mixer.music_track(), None, "held under the fanfare");
        mixer.apply(Command::CutHeld);
        let mut out = vec![0.0f32; 2 * 4_410];
        mixer.render(&mut out, 2);
        assert_eq!(mixer.voice_count(), 0, "cut in 80 ms; the blip ran out too");
        assert_eq!(mixer.music_track(), Some(Tone::LoopA));
    }

    #[test]
    fn effects_off_silences_effects_and_keeps_music() {
        let mut mixer = Mixer::new(RATE);
        mixer.apply(Command::Enable {
            effects: false,
            music: true,
        });
        mixer.apply(play(Tone::Blip));
        assert_eq!(mixer.voice_count(), 0);
        mixer.apply(Command::Music(Some(Tone::LoopA)));
        let mut out = vec![0.0f32; 2 * RATE as usize];
        mixer.render(&mut out, 2);
        assert!(out.iter().any(|s| s.abs() > 0.01), "music still plays");
    }

    #[test]
    fn mono_and_wide_layouts_are_filled() {
        let mut mixer = Mixer::new(RATE);
        mixer.apply(Command::Play {
            sound: Tone::Blip,
            gain: 1.0,
            pan: -1.0,
            pitch: 1.0,
            duck: 0.0,
        });
        let mut mono = vec![0.0f32; 512];
        mixer.render(&mut mono, 1);
        assert!(mono.iter().any(|s| s.abs() > 0.01), "mono gets the sum");
        let mut quad = vec![0.0f32; 4 * 512];
        mixer.render(&mut quad, 4);
        let (left, right, rest) = quad.chunks(4).fold((0.0f32, 0.0f32, 0.0f32), |acc, f| {
            (
                acc.0 + f[0].abs(),
                acc.1 + f[1].abs(),
                acc.2 + f[2].abs() + f[3].abs(),
            )
        });
        assert!(left > 1.0 && right < 1e-3, "panned hard left");
        assert_eq!(rest, 0.0, "channels past two are silent");
    }

    #[test]
    fn the_config_sets_the_voice_limit() {
        let config = MixerConfig {
            voices: 3,
            ..MixerConfig::default()
        };
        let mut mixer = Mixer::<Tone>::with_config(config, RATE);
        for _ in 0..10 {
            mixer.apply(play(Tone::Blip));
        }
        assert_eq!(mixer.voice_count(), 3);
    }
}
