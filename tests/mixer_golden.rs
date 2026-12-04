//! The mixers' output, pinned: a fixed script of commands over fixed clips,
//! rendered by `chip8::Mixer` and by `advanced::Mixer`, must come out as it
//! did when this file was written (0.1.0, before the mixers were
//! refactored). A refactoring that moves either mixer's code must leave
//! every bit of these renders as it is, so the goldens here are never
//! updated to make a test pass: a change to them is a change to what every
//! consumer hears, and needs a reason and a CHANGELOG entry.
//!
//! Two levels of check. The RMS of every tenth of a second, to four
//! decimals, holds on any platform. The FNV-1a checksum of the float frames
//! is exact, and the limiter's `tanh` and the crossfade's `sin` come from
//! the platform's libm, so it is asserted where the goldens were taken
//! (Linux on x86-64, the CI runner) and printed elsewhere.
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
/// four decimals.
fn fingerprint(frames: &[f32], channels: usize) -> Vec<f32> {
    frames
        .chunks(WINDOW * channels)
        .map(|w| {
            let rms = (w.iter().map(|s| s * s).sum::<f32>() / w.len() as f32).sqrt();
            (rms * 10_000.0).round() / 10_000.0
        })
        .collect()
}

/// The checksum is asserted where it was taken.
fn exact_platform() -> bool {
    cfg!(all(target_os = "linux", target_arch = "x86_64"))
}

fn check(name: &str, frames: &[f32], channels: usize, checksum: u64, expected: &[f32]) {
    let got = fingerprint(frames, channels);
    let sum = fnv1a(frames);
    if std::env::var("SONOMORPH_MIXER_GOLDEN").is_ok_and(|v| v == "print") {
        println!("{name}: checksum 0x{sum:016x}");
        println!("{name}: fingerprint {got:?}");
    }
    assert_eq!(got.len(), expected.len(), "{name}: windows");
    for (i, (g, e)) in got.iter().zip(expected).enumerate() {
        assert!(
            (g - e).abs() <= 2e-4,
            "{name}: window {i} ({:.2} s) renders {g}, the golden is {e}",
            i as f32 / 10.0
        );
    }
    if exact_platform() {
        assert_eq!(
            sum, checksum,
            "{name}: the frames are not bit for bit the golden"
        );
    } else {
        eprintln!("{name}: checksum 0x{sum:016x} not asserted on this platform");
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
    0.0107, 0.36, 0.3607, 0.1497, 0.1475, 0.3463, 0.3456, 0.3453, 0.3454, 0.3459, 0.3459, 0.3454,
    0.3452, 0.3453, 0.3459, 0.3459, 0.1833, 0.4457, 0.4452, 0.4451, 0.0169, 0.0162, 0.0108, 0.0069,
    0.0044, 0.0319, 0.0628, 0.0703, 0.0668, 0.0575, 0.046, 0.0405, 0.3543, 0.3414, 0.296, 0.2664,
    0.2641, 0.2671, 0.2769, 0.2824, 0.089, 0.0262, 0.0444, 0.0628, 0.0811, 0.2646, 0.2697, 0.2758,
    0.2828, 0.2909,
];
const CHIP8_MONO: u64 = 0x4bd01da4b594fbbe;
const CHIP8_MONO_RMS: [f32; 50] = [
    0.0107, 0.3383, 0.339, 0.1291, 0.1266, 0.3463, 0.3456, 0.3453, 0.3454, 0.3459, 0.3459, 0.3454,
    0.3452, 0.3453, 0.3459, 0.3459, 0.1833, 0.4457, 0.4452, 0.4451, 0.0169, 0.0162, 0.0108, 0.0069,
    0.0044, 0.0319, 0.0628, 0.0703, 0.0668, 0.0575, 0.046, 0.0405, 0.3488, 0.3398, 0.2955, 0.2664,
    0.2641, 0.2671, 0.2769, 0.2824, 0.089, 0.0262, 0.0444, 0.0628, 0.0811, 0.259, 0.2643, 0.2705,
    0.2777, 0.2859,
];
const ADVANCED_STEREO: u64 = 0x8053a61b40ad668d;
const ADVANCED_STEREO_RMS: [f32; 50] = [
    0.0135, 0.3602, 0.3614, 0.1513, 0.1482, 0.2593, 0.2549, 0.1784, 0.0117, 0.013, 0.0363, 0.0719,
    0.0824, 0.0733, 0.0648, 0.0608, 0.0582, 0.4481, 0.4453, 0.4462, 0.0561, 0.043, 0.0231, 0.0128,
    0.0069, 0.0493, 0.1045, 0.1346, 0.1444, 0.1442, 0.1341, 0.1261, 0.3623, 0.3359, 0.203, 0.1417,
    0.135, 0.1472, 0.1582, 0.1671, 0.0547, 0.0333, 0.0557, 0.077, 0.0972, 0.2708, 0.2757, 0.2803,
    0.2871, 0.2905,
];
const ADVANCED_MONO: u64 = 0xc6f7f1bda7519753;
const ADVANCED_MONO_RMS: [f32; 50] = [
    0.0096, 0.3378, 0.3381, 0.1282, 0.1261, 0.1839, 0.1797, 0.1241, 0.0094, 0.0126, 0.0363, 0.0719,
    0.0824, 0.0733, 0.0648, 0.0608, 0.0582, 0.4481, 0.4453, 0.4462, 0.0561, 0.043, 0.0231, 0.0128,
    0.0069, 0.0493, 0.1045, 0.1346, 0.1444, 0.1442, 0.1338, 0.1238, 0.324, 0.2993, 0.1906, 0.1157,
    0.0965, 0.1031, 0.1109, 0.1183, 0.0403, 0.0238, 0.0392, 0.0535, 0.0686, 0.2537, 0.2555, 0.2569,
    0.2605, 0.262,
];
const ADVANCED_MULAW: u64 = 0x4edc4b1cac4f6631;
const ADVANCED_MULAW_RMS: [f32; 50] = [
    0.0168, 0.361, 0.3632, 0.1536, 0.1491, 0.3467, 0.3459, 0.3455, 0.3455, 0.3459, 0.3459, 0.3454,
    0.3452, 0.3453, 0.3459, 0.3459, 0.1833, 0.4456, 0.4452, 0.4453, 0.0255, 0.0239, 0.0155, 0.0096,
    0.0059, 0.0418, 0.0853, 0.099, 0.0972, 0.086, 0.0703, 0.0629, 0.3563, 0.3287, 0.206, 0.1602,
    0.1632, 0.1799, 0.1937, 0.2041, 0.0676, 0.0409, 0.0684, 0.095, 0.1197, 0.2794, 0.287, 0.2944,
    0.3011, 0.3068,
];
