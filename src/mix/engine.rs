//! The state machine both mixers run: effects as one-shot voices with a
//! gain, a stereo position and a fade; stingers that duck the music; one
//! looping music track, crossfaded on change and held back while a sound
//! that holds the music plays. An engine supplies what its voices and
//! tracks read and its music gain law ([`Backend`]); voice stealing, the
//! duck, level and volume envelopes, the hold, the crossfade bookkeeping
//! and the soft limit are here, once.
//!
//! It runs inside the audio callback: it allocates nothing after
//! construction and blocks on nothing. The `mixer_golden` integration test
//! pins both engines' output bit for bit, so a change here is heard by
//! neither unless it means to be.

use std::marker::PhantomData;

use super::{pan_gains, Command, MixerConfig};

/// The rates a source is built for.
pub(crate) struct Rates {
    /// Mu-law samples per output frame at pitch 1.
    pub(crate) rate_ratio: f64,
    /// The device's rate, in Hz.
    pub(crate) output_rate: f32,
}

/// What an effect voice reads: a source played once.
pub(crate) trait OneShot: Send + 'static {
    /// The next frame, left and right (a mono source gives both the same),
    /// and the source advances. Silence past the end.
    fn next(&mut self) -> (f32, f32);
    /// Whether the last frame has been read: the voice is then freed.
    fn finished(&self) -> bool;
}

/// What a music track reads: a source that loops.
pub(crate) trait Looping: Send + 'static {
    /// The next frame, left and right, and the source advances.
    fn next(&mut self) -> (f32, f32);
}

/// An engine's sources and its music gain law.
pub(crate) trait Backend: 'static {
    /// The program's sound handle.
    type Sound: Copy + PartialEq + Send + 'static;
    type OneShot: OneShot;
    type Looping: Looping;

    /// The voice for `sound` at `pitch` (a playback rate, at least 0.05),
    /// or `None` when there is nothing to play (a clip that does not
    /// decode).
    fn one_shot(sound: Self::Sound, pitch: f64, rates: &Rates) -> Option<Self::OneShot>;

    /// The track for `sound`.
    fn looping(sound: Self::Sound, rates: &Rates) -> Self::Looping;

    /// Whether a music change waits until `sound` has finished.
    fn holds_music(sound: Self::Sound) -> bool;

    /// How `sound` ranks when a voice must be stolen.
    fn priority(sound: Self::Sound) -> u8;

    /// A track's `sample` at crossfade position `level` (0..1) under the
    /// music's gain: each engine's own curve, in its own order of
    /// multiplication, so its output is bit for bit what it was before the
    /// state machine was shared.
    fn crossfade(sample: f32, level: f32, music_gain: f32) -> f32;
}

struct Voice<O> {
    source: O,
    left: f32,
    right: f32,
    /// New music waits while this voice sounds.
    holds_music: bool,
    /// Stolen after every voice of a lower one.
    priority: u8,
    /// 1 while playing; falls to 0 at `fade_step` a frame once cut.
    fade: f32,
    fade_step: f32,
}

pub(crate) struct Track<B: Backend> {
    sound: B::Sound,
    pub(crate) source: B::Looping,
    /// 0..1 crossfade position, moving toward `target`.
    level: f32,
    target: f32,
}

/// Effects, stingers and one music loop, mixed into a stereo stream.
/// Each engine's public `Mixer` wraps one of these.
pub(crate) struct Mixer<B: Backend> {
    config: MixerConfig,
    rates: Rates,
    voices: Vec<Voice<B::OneShot>>,
    /// The playing loop first; at most one fading one after it.
    pub(crate) music: Vec<Track<B>>,
    music_level: f32,
    music_level_now: f32,
    duck_secs: f32,
    duck_now: f32,
    effects_on: bool,
    music_on: bool,
    /// The volume asked for, and where its easing is now.
    volume: f32,
    volume_now: f32,
    /// A music change waiting for the held sounds to finish.
    pending: Option<Option<B::Sound>>,
    /// `fn() -> B`, not `B`: the mixer is `Send` whatever the marker is.
    backend: PhantomData<fn() -> B>,
}

impl<B: Backend> Mixer<B> {
    pub(crate) fn with_config(config: MixerConfig, output_rate: u32) -> Self {
        let voices = config.voices.max(1);
        Self {
            config: MixerConfig { voices, ..config },
            rates: Rates {
                rate_ratio: f64::from(config.sample_rate) / f64::from(output_rate.max(1)),
                output_rate: output_rate.max(1) as f32,
            },
            voices: Vec::with_capacity(voices),
            music: Vec::with_capacity(2),
            music_level: 1.0,
            music_level_now: 1.0,
            duck_secs: 0.0,
            duck_now: 1.0,
            effects_on: true,
            music_on: true,
            volume: 1.0,
            volume_now: 1.0,
            pending: None,
            backend: PhantomData,
        }
    }

    pub(crate) fn config(&self) -> &MixerConfig {
        &self.config
    }

    /// Whether a sound that holds the music is still sounding.
    pub(crate) fn music_held(&self) -> bool {
        self.voices.iter().any(|v| v.holds_music && v.fade > 0.0)
    }

    /// Crossfade to `next` now.
    fn switch_music(&mut self, next: Option<B::Sound>) {
        if self.music_track() == next {
            return;
        }
        for playing in &mut self.music {
            playing.target = 0.0;
        }
        self.music.retain(|l| l.level > 0.0);
        if self.music.len() > 1 {
            // Never more than one loop fading out: drop the quietest.
            self.music.truncate(1);
        }
        if let Some(sound) = next {
            self.music.insert(
                0,
                Track {
                    sound,
                    source: B::looping(sound, &self.rates),
                    level: 0.0,
                    target: 1.0,
                },
            );
        }
    }

    /// Carries out one command.
    pub(crate) fn apply(&mut self, command: Command<B::Sound>) {
        match command {
            Command::Play {
                sound,
                gain,
                pan,
                pitch,
                duck,
            } => {
                if !self.effects_on {
                    return;
                }
                if duck > 0.0 {
                    self.duck_secs = self.duck_secs.max(duck);
                }
                let pitch = f64::from(pitch.max(0.05));
                let Some(source) = B::one_shot(sound, pitch, &self.rates) else {
                    return;
                };
                let holds_music = B::holds_music(sound);
                let priority = B::priority(sound);
                if self.voices.len() >= self.config.voices {
                    // Steal the lowest-ranked voice, the oldest among
                    // equals; a sound that holds the music outranks any
                    // that does not. A sound outranked by every voice is
                    // not played.
                    let rank = |holds: bool, priority: u8| (u8::from(holds), priority);
                    let Some(victim) = self
                        .voices
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, v)| rank(v.holds_music, v.priority))
                        .filter(|(_, v)| {
                            rank(v.holds_music, v.priority) <= rank(holds_music, priority)
                        })
                        .map(|(i, _)| i)
                    else {
                        return;
                    };
                    self.voices.remove(victim);
                }
                let (l, r) = pan_gains(pan);
                self.voices.push(Voice {
                    source,
                    left: gain * l,
                    right: gain * r,
                    holds_music,
                    priority,
                    fade: 1.0,
                    fade_step: 0.0,
                });
            }
            Command::Music(next) => {
                if next.is_some() && self.music_held() {
                    // The old track still fades out now; the new one waits
                    // for the held sounds to finish (`render`).
                    self.switch_music(None);
                    self.pending = Some(next);
                } else {
                    self.pending = None;
                    self.switch_music(next);
                }
            }
            Command::CutHeld => {
                let step = 1.0 / (self.config.cut_secs * self.rates.output_rate);
                for voice in self.voices.iter_mut().filter(|v| v.holds_music) {
                    voice.fade_step = step;
                }
            }
            Command::MusicLevel(level) => self.music_level = level.clamp(0.0, 1.0),
            Command::Volume(volume) => self.volume = volume.clamp(0.0, 1.0),
            Command::Enable { effects, music } => {
                self.effects_on = effects;
                self.music_on = music;
                if !effects {
                    self.voices.clear();
                }
            }
        }
    }

    /// Fills `out` (interleaved, `channels` per frame) with the mix. One
    /// channel gets both sides summed; past two, the rest are silent.
    pub(crate) fn render(&mut self, out: &mut [f32], channels: usize) {
        let channels = channels.max(1);
        let dt = 1.0 / self.rates.output_rate;
        let fade_step = dt / self.config.crossfade_secs;
        let MixerConfig {
            music_gain,
            duck_level,
            duck_release_secs,
            master,
            ..
        } = self.config;
        for frame in out.chunks_mut(channels) {
            let (mut left, mut right) = (0.0f32, 0.0f32);
            for voice in &mut self.voices {
                let (l, r) = voice.source.next();
                left += l * voice.fade * voice.left;
                right += r * voice.fade * voice.right;
                voice.fade = (voice.fade - voice.fade_step).max(0.0);
            }
            // Music: level eases toward its target (pause, mode), the duck
            // holds while a stinger plays and releases after.
            let music_target = if self.music_on { self.music_level } else { 0.0 };
            self.music_level_now += (music_target - self.music_level_now) * (dt * 6.0).min(1.0);
            if self.duck_secs > 0.0 {
                self.duck_secs -= dt;
                self.duck_now += (duck_level - self.duck_now) * (dt * 30.0).min(1.0);
            } else {
                self.duck_now += (1.0 - self.duck_now) * (dt / duck_release_secs * 4.0).min(1.0);
            }
            let music_gain = music_gain * self.music_level_now * self.duck_now;
            // The volume eases like the music level. At 1, asked for or
            // reached, it multiplies by exactly 1: nothing changes.
            self.volume_now += (self.volume - self.volume_now) * (dt * 6.0).min(1.0);
            for track in &mut self.music {
                track.level = if track.level < track.target {
                    (track.level + fade_step).min(track.target)
                } else {
                    (track.level - fade_step).max(track.target)
                };
                let (l, r) = track.source.next();
                left += B::crossfade(l, track.level, music_gain);
                right += B::crossfade(r, track.level, music_gain);
            }
            // Soft limit: transparent at normal levels, never a hard clip
            // when a dozen sounds start on the same frame.
            let (l, r) = (
                (left * master * self.volume_now).tanh(),
                (right * master * self.volume_now).tanh(),
            );
            match frame {
                [mono] => *mono = (l + r) * 0.5,
                [a, b, rest @ ..] => {
                    *a = l;
                    *b = r;
                    rest.fill(0.0);
                }
                [] => {}
            }
        }
        self.voices.retain(|v| !v.source.finished() && v.fade > 0.0);
        self.music.retain(|t| t.target > 0.0 || t.level > 0.0);
        if self.pending.is_some() && !self.music_held() {
            if let Some(next) = self.pending.take() {
                self.switch_music(next);
            }
        }
    }

    /// Voices sounding now (effects and stingers).
    pub(crate) fn voice_count(&self) -> usize {
        self.voices.len()
    }

    /// Each voice's rank, oldest first: whether it holds the music, and
    /// its priority.
    #[cfg(test)]
    pub(crate) fn ranks(&self) -> Vec<(bool, u8)> {
        self.voices
            .iter()
            .map(|v| (v.holds_music, v.priority))
            .collect()
    }

    /// The loop the music is heading to: the one playing or fading in.
    pub(crate) fn music_track(&self) -> Option<B::Sound> {
        self.music
            .first()
            .filter(|l| l.target > 0.0)
            .map(|l| l.sound)
    }
}
