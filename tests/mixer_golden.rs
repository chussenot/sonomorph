//! The mixers' output, pinned: a fixed script of commands over fixed clips,
//! rendered by `chip8::Mixer` and by `advanced::Mixer`, must come out as it
//! did when this file was written (0.1.0, before the mixers were
//! refactored). A refactoring that moves either mixer's code must leave
//! every bit of these renders as it is, so the goldens here are never
//! updated to make a test pass: a change to them is a change to what every
//! consumer hears, and needs a reason and a CHANGELOG entry.
//!
//! Two levels of check. The RMS of every tenth of a second, to six
//! decimals, holds on any platform: the limiter's `tanh` and the pan's
//! `cos` and `sin` come from the platform's libm and differ by an ulp
//! between machines, which moves an RMS by less than 1e-7. The FNV-1a
//! checksum of the float frames is exact to the bit, so it holds only on
//! the machine whose libm the goldens were taken with: it is asserted with
//! `SONOMORPH_MIXER_GOLDEN=exact` (the way to prove a refactoring
//! bit-exact on one machine, before and after) and printed otherwise.
//!
//! The clips are made with integer arithmetic only, so they are the same
//! bytes everywhere: a triangle wave and a linear-congruential noise, in
//! mu-law; and the QOA reference stream the decoder is checked against.
//!
//! `SONOMORPH_MIXER_GOLDEN=print cargo test --test mixer_golden -- --nocapture`
//! prints what a platform renders, to compare by hand.

use sonomorph::advanced;
use sonomorph::chip8::{self, mulaw, Command, MixerConfig};

/// The device's rate: not the clips', so every path resamples.
const RATE: u32 = 48_000;
/// Frames per callback: 10 ms, as a device might give.
const BUFFER: usize = 480;
/// Callbacks rendered: 5 s.
const BUFFERS: usize = 500;
/// Frames per fingerprint window: a tenth of a second.
const WINDOW: usize = RATE as usize / 10;

/// 12,000 stereo frames of QOA at 48 kHz, from the reference encoder.
const REF_QOA: &[u8] = include_bytes!("../src/advanced/testdata/ref.qoa");

/// A triangle wave at the mixers' default rate (22 050 Hz): `period`
/// samples long, `secs` of it, `peak` out of 32 767, mu-law encoded.
fn triangle(secs: f32, period: usize, peak: i32) -> Vec<u8> {
    let n = (secs * MixerConfig::default().sample_rate) as usize;
    (0..n)
        .map(|i| {
            let phase = (i % period) as i32;
            let half = period as i32 / 2;
            // Up for half a period, down for the other half.
            let tri = if phase < half {
                -peak + 2 * peak * phase / half
            } else {
                peak - 2 * peak * (phase - half) / half
            };
            mulaw::encode(tri as i16)
        })
        .collect()
}

/// Noise from a linear congruential generator, `secs` long.
fn noise(secs: f32, seed: u32) -> Vec<u8> {
    let n = (secs * MixerConfig::default().sample_rate) as usize;
    let mut state = seed;
    (0..n)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            mulaw::encode(((state >> 16) as i16) / 2)
        })
        .collect()
}

fn leak(bytes: Vec<u8>) -> &'static [u8] {
    Box::leak(bytes.into_boxed_slice())
}

/// The sounds, made once: effects, a stinger, two loops.
struct Bank {
    blip: &'static [u8],
    hit: &'static [u8],
    fanfare: &'static [u8],
    loop_a: &'static [u8],
    loop_b: &'static [u8],
}

fn bank() -> &'static Bank {
    static BANK: std::sync::OnceLock<Bank> = std::sync::OnceLock::new();
    BANK.get_or_init(|| Bank {
        blip: leak(triangle(0.2, 25, 26_000)),
        hit: leak(noise(0.3, 7)),
        fanfare: leak(triangle(1.5, 50, 20_000)),
        loop_a: leak(triangle(1.0, 100, 16_000)),
        loop_b: leak(noise(0.8, 99)),
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cue {
    Blip,
    Hit,
    /// Holds the music.
    Fanfare,
    LoopA,
    LoopB,
    /// The QOA reference as a one-shot that holds the music.
    Stinger,
    /// The QOA reference as a loop.
    Track,
    /// Bytes that are not QOA: the advanced mixer skips it.
    Broken,
}

impl chip8::Sound for Cue {
    fn pcm(self) -> &'static [u8] {
        let b = bank();
        match self {
            Cue::Blip => b.blip,
            Cue::Hit => b.hit,
            Cue::Fanfare | Cue::Stinger => b.fanfare,
            Cue::LoopA | Cue::Track => b.loop_a,
            Cue::LoopB | Cue::Broken => b.loop_b,
        }
    }

    fn holds_music(self) -> bool {
        matches!(self, Cue::Fanfare | Cue::Stinger)
    }
}

impl advanced::Sound for Cue {
    fn clip(self) -> advanced::Clip {
        let b = bank();
        match self {
            Cue::Blip => advanced::Clip::MuLaw(b.blip),
            Cue::Hit => advanced::Clip::MuLaw(b.hit),
            Cue::Fanfare => advanced::Clip::MuLaw(b.fanfare),
            Cue::LoopA => advanced::Clip::MuLaw(b.loop_a),
            Cue::LoopB => advanced::Clip::MuLaw(b.loop_b),
            Cue::Stinger | Cue::Track => advanced::Clip::Qoa(REF_QOA),
            Cue::Broken => advanced::Clip::Qoa(b"not a qoa stream"),
        }
    }

    fn holds_music(self) -> bool {
        matches!(self, Cue::Fanfare | Cue::Stinger)
    }
}

fn play(sound: Cue, gain: f32, pan: f32, pitch: f32, duck: f32) -> Command<Cue> {
    Command::Play {
        sound,
        gain,
        pan,
        pitch,
        duck,
    }
}

/// The script: at which callback each command is sent. It walks through
/// every path of the state machine: effects with pan and pitch, a duck, a
/// stinger holding a music change, a level change, a cut, the sound modes,
/// silence, and more effects than there are voices.
fn script(loop_a: Cue, loop_b: Cue, stinger: Cue) -> Vec<(usize, Command<Cue>)> {
    vec![
        (0, Command::Music(Some(loop_a))),
        (10, play(Cue::Blip, 0.8, -0.5, 1.0, 0.0)),
        (30, play(Cue::Hit, 0.6, 0.7, 1.5, 0.3)),
        (50, play(stinger, 1.0, 0.0, 1.0, 0.5)),
        (51, Command::Music(Some(loop_b))),
        (120, Command::MusicLevel(0.3)),
        (160, Command::CutHeld),
        (170, play(Cue::Blip, 1.0, 0.0, 0.5, 0.0)),
        (
            200,
            Command::Enable {
                effects: false,
                music: true,
            },
        ),
        (201, play(Cue::Hit, 1.0, 0.0, 1.0, 0.0)),
        (
            210,
            Command::Enable {
                effects: true,
                music: false,
            },
        ),
        (
            250,
            Command::Enable {
                effects: true,
                music: true,
            },
        ),
        (251, Command::MusicLevel(1.0)),
        (252, Command::Music(None)),
        (300, Command::Music(Some(loop_a))),
        (300, Command::Music(Some(loop_a))),
        (320, play(Cue::Blip, 0.5, -1.0, 1.0, 0.0)),
        (320, play(Cue::Blip, 0.5, 1.0, 1.1, 0.0)),
        (320, play(Cue::Hit, 0.5, 0.0, 0.9, 0.0)),
        (320, play(Cue::Blip, 0.5, 0.2, 1.2, 0.0)),
        (320, play(Cue::Hit, 0.5, -0.2, 1.0, 0.0)),
        (321, play(Cue::Broken, 1.0, 0.0, 1.0, 0.0)),
        (400, Command::Music(Some(loop_b))),
        (401, Command::Music(Some(loop_a))),
        (450, play(Cue::Fanfare, 0.7, 0.3, 1.0, 0.0)),
    ]
}

/// A mixer of either engine, driven the same way.
trait Driven {
    fn apply(&mut self, command: Command<Cue>);
    fn render(&mut self, out: &mut [f32], channels: usize);
}

impl Driven for chip8::Mixer<Cue> {
    fn apply(&mut self, command: Command<Cue>) {
        chip8::Mixer::apply(self, command);
    }
    fn render(&mut self, out: &mut [f32], channels: usize) {
        chip8::Mixer::render(self, out, channels);
    }
}

impl Driven for advanced::Mixer<Cue> {
    fn apply(&mut self, command: Command<Cue>) {
        advanced::Mixer::apply(self, command);
    }
    fn render(&mut self, out: &mut [f32], channels: usize) {
        advanced::Mixer::render(self, out, channels);
    }
}

fn config() -> MixerConfig {
    MixerConfig {
        // Four voices, so the burst at callback 320 steals.
        voices: 4,
        ..MixerConfig::default()
    }
}

/// Runs the script and returns every frame rendered.
fn perform(mixer: &mut impl Driven, script: &[(usize, Command<Cue>)], channels: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(BUFFERS * BUFFER * channels);
    let mut buffer = vec![0.0f32; BUFFER * channels];
    for at in 0..BUFFERS {
        for (_, command) in script.iter().filter(|(when, _)| *when == at) {
            mixer.apply(*command);
        }
        mixer.render(&mut buffer, channels);
        out.extend_from_slice(&buffer);
    }
    out
}

/// FNV-1a over the frames as little-endian bytes, as `tests/render.rs`
/// checks the chip8 engine's renders.
fn fnv1a(frames: &[f32]) -> u64 {
    frames
        .iter()
        .flat_map(|s| s.to_le_bytes())
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
}

/// The RMS of each window of a tenth of a second, over all channels, to
/// six decimals. Summed in f64 so the sum's own rounding is below that.
fn fingerprint(frames: &[f32], channels: usize) -> Vec<f32> {
    frames
        .chunks(WINDOW * channels)
        .map(|w| {
            let power = w.iter().map(|&s| f64::from(s) * f64::from(s)).sum::<f64>();
            let rms = (power / w.len() as f64).sqrt();
            ((rms * 1_000_000.0).round() / 1_000_000.0) as f32
        })
        .collect()
}

/// A libm's ulp on a sample moves a window's RMS by under 1e-7; the
/// rounding to six decimals by up to 5e-7 on each side.
const TOLERANCE: f32 = 2e-6;

fn check(name: &str, frames: &[f32], channels: usize, checksum: u64, expected: &[f32]) {
    let got = fingerprint(frames, channels);
    let sum = fnv1a(frames);
    let mode = std::env::var("SONOMORPH_MIXER_GOLDEN").unwrap_or_default();
    if mode == "print" {
        println!("{name}: checksum 0x{sum:016x}");
        println!("{name}: fingerprint {got:?}");
        return;
    }
    assert_eq!(got.len(), expected.len(), "{name}: windows");
    for (i, (g, e)) in got.iter().zip(expected).enumerate() {
        assert!(
            (g - e).abs() <= TOLERANCE,
            "{name}: window {i} ({:.2} s) renders {g}, the golden is {e}",
            i as f32 / 10.0
        );
    }
    if mode == "exact" {
        assert_eq!(
            sum, checksum,
            "{name}: the frames are not bit for bit the golden"
        );
    } else {
        eprintln!("{name}: checksum 0x{sum:016x} (asserted with SONOMORPH_MIXER_GOLDEN=exact)");
    }
}

#[test]
fn the_chip8_mixer_renders_the_script_as_it_did() {
    let script = script(Cue::LoopA, Cue::LoopB, Cue::Fanfare);
    let stereo = perform(&mut chip8::Mixer::with_config(config(), RATE), &script, 2);
    check("chip8 stereo", &stereo, 2, CHIP8_STEREO, &CHIP8_STEREO_RMS);
    let mono = perform(&mut chip8::Mixer::with_config(config(), RATE), &script, 1);
    check("chip8 mono", &mono, 1, CHIP8_MONO, &CHIP8_MONO_RMS);
}

#[test]
fn the_advanced_mixer_renders_the_script_as_it_did() {
    // The same script, with QOA where the engine's music comes from.
    let script = script(Cue::Track, Cue::LoopB, Cue::Stinger);
    let stereo = perform(
        &mut advanced::Mixer::with_config(config(), RATE),
        &script,
        2,
    );
    check(
        "advanced stereo",
        &stereo,
        2,
        ADVANCED_STEREO,
        &ADVANCED_STEREO_RMS,
    );
    let mono = perform(
        &mut advanced::Mixer::with_config(config(), RATE),
        &script,
        1,
    );
    check("advanced mono", &mono, 1, ADVANCED_MONO, &ADVANCED_MONO_RMS);
}

#[test]
fn the_advanced_mixer_on_mu_law_only_matches_its_own_golden() {
    // Mu-law clips through the advanced mixer: the same script as chip8's,
    // which differs from chip8's output only by the crossfade curve.
    let script = script(Cue::LoopA, Cue::LoopB, Cue::Fanfare);
    let stereo = perform(
        &mut advanced::Mixer::with_config(config(), RATE),
        &script,
        2,
    );
    check(
        "advanced mu-law",
        &stereo,
        2,
        ADVANCED_MULAW,
        &ADVANCED_MULAW_RMS,
    );
}

// The goldens, taken on 0.1.0 (Linux, x86-64, Rust 1.97).
const CHIP8_STEREO: u64 = 0x93899f981791785f;
const CHIP8_STEREO_RMS: [f32; 50] = [
    0.010690, 0.360040, 0.360709, 0.149708, 0.147533, 0.346283, 0.345617, 0.345305, 0.345432,
    0.345890, 0.345916, 0.345383, 0.345160, 0.345348, 0.345860, 0.345916, 0.183318, 0.445680,
    0.445165, 0.445099, 0.016864, 0.016159, 0.010824, 0.006900, 0.004425, 0.031862, 0.062772,
    0.070263, 0.066803, 0.057545, 0.045973, 0.040507, 0.354280, 0.341434, 0.295993, 0.266449,
    0.264125, 0.267126, 0.276928, 0.282360, 0.088991, 0.026237, 0.044418, 0.062762, 0.081083,
    0.264630, 0.269730, 0.275771, 0.282832, 0.290871,
];
const CHIP8_MONO: u64 = 0x4bd01da4b594fbbe;
const CHIP8_MONO_RMS: [f32; 50] = [
    0.010690, 0.338260, 0.339023, 0.129083, 0.126637, 0.346283, 0.345617, 0.345305, 0.345432,
    0.345890, 0.345916, 0.345383, 0.345160, 0.345348, 0.345860, 0.345916, 0.183318, 0.445680,
    0.445165, 0.445099, 0.016864, 0.016159, 0.010824, 0.006900, 0.004425, 0.031862, 0.062772,
    0.070263, 0.066803, 0.057545, 0.045973, 0.040507, 0.348763, 0.339813, 0.295456, 0.266449,
    0.264125, 0.267126, 0.276928, 0.282360, 0.088991, 0.026237, 0.044418, 0.062762, 0.081083,
    0.259011, 0.264257, 0.270453, 0.277672, 0.285874,
];
const ADVANCED_STEREO: u64 = 0x8053a61b40ad668d;
const ADVANCED_STEREO_RMS: [f32; 50] = [
    0.013499, 0.360224, 0.361408, 0.151262, 0.148210, 0.259269, 0.254911, 0.178362, 0.011750,
    0.013017, 0.036319, 0.071855, 0.082395, 0.073325, 0.064758, 0.060803, 0.058194, 0.448057,
    0.445300, 0.446243, 0.056133, 0.043036, 0.023133, 0.012799, 0.006938, 0.049342, 0.104470,
    0.134584, 0.144416, 0.144236, 0.134063, 0.126143, 0.362286, 0.335877, 0.202969, 0.141703,
    0.134990, 0.147174, 0.158154, 0.167145, 0.054684, 0.033264, 0.055725, 0.076989, 0.097209,
    0.270753, 0.275671, 0.280339, 0.287071, 0.290477,
];
const ADVANCED_MONO: u64 = 0xc6f7f1bda7519753;
const ADVANCED_MONO_RMS: [f32; 50] = [
    0.009645, 0.337777, 0.338079, 0.128181, 0.126135, 0.183934, 0.179688, 0.124092, 0.009364,
    0.012644, 0.036319, 0.071855, 0.082395, 0.073325, 0.064758, 0.060803, 0.058194, 0.448057,
    0.445300, 0.446243, 0.056133, 0.043036, 0.023133, 0.012799, 0.006938, 0.049342, 0.104470,
    0.134584, 0.144416, 0.144236, 0.133762, 0.123800, 0.323979, 0.299324, 0.190592, 0.115663,
    0.096544, 0.103071, 0.110915, 0.118348, 0.040309, 0.023774, 0.039182, 0.053532, 0.068552,
    0.253676, 0.255513, 0.256911, 0.260529, 0.261973,
];
const ADVANCED_MULAW: u64 = 0x4edc4b1cac4f6631;
const ADVANCED_MULAW_RMS: [f32; 50] = [
    0.016760, 0.361036, 0.363178, 0.153619, 0.149128, 0.346701, 0.345903, 0.345480, 0.345520,
    0.345915, 0.345916, 0.345383, 0.345160, 0.345348, 0.345860, 0.345916, 0.183318, 0.445638,
    0.445207, 0.445272, 0.025484, 0.023907, 0.015549, 0.009568, 0.005883, 0.041815, 0.085319,
    0.099003, 0.097188, 0.085981, 0.070250, 0.062851, 0.356292, 0.328729, 0.206043, 0.160233,
    0.163191, 0.179947, 0.193679, 0.204135, 0.067640, 0.040908, 0.068437, 0.094957, 0.119720,
    0.279361, 0.287037, 0.294358, 0.301066, 0.306845,
];
