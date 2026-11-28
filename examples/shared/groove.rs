//! The eight bars `live` and `live_offline` play, as events: a groove on
//! the library's drum machine, bass and sequence synth, with a hand on the
//! sequence's filter, resonance and pan. Shared so that what is simulated
//! is what is played.
#![allow(dead_code)] // each example uses its half

use std::io::Write;

use sonomorph::advanced::{LiveEvent, Param, Target};

pub const BPM: f64 = 114.0;
pub const BARS: u32 = 8;
/// Sixteenths in the piece.
pub const STEPS: u32 = BARS * 16;
/// Seconds left for reverbs and echoes after the last step.
pub const TAIL_SECS: f64 = 3.0;

/// The instruments a rig must have, in the order of [`Band`]'s fields.
pub const NAMES: [&str; 6] = [
    "kit_kick",
    "kit_hat",
    "kit_snare",
    "kit_snare_wires",
    "band_bass",
    "synth_sequence",
];

/// The rig's instruments, by index.
#[derive(Clone, Copy)]
pub struct Band {
    pub kick: u8,
    pub hat: u8,
    pub snare: u8,
    pub wires: u8,
    pub bass: u8,
    pub seq: u8,
}

impl Band {
    /// From a lookup of each of [`NAMES`]; the name that is missing, if one is.
    pub fn find(index_of: impl Fn(&str) -> Option<u8>) -> Result<Self, &'static str> {
        let mut found = [0_u8; 6];
        for (slot, name) in found.iter_mut().zip(NAMES) {
            *slot = index_of(name).ok_or(name)?;
        }
        let [kick, hat, snare, wires, bass, seq] = found;
        Ok(Band {
            kick,
            hat,
            snare,
            wires,
            bass,
            seq,
        })
    }
}

/// The bass line, a bar of sixteenths each: (step, MIDI note, steps held).
const BASS: [&[(u32, f32, u32)]; 4] = [
    &[
        (0, 29.0, 3),
        (3, 41.0, 1),
        (4, 29.0, 2),
        (6, 41.0, 2),
        (8, 29.0, 2),
        (11, 41.0, 1),
        (12, 41.0, 2),
        (14, 36.0, 2),
    ],
    &[
        (0, 38.0, 3),
        (3, 50.0, 1),
        (4, 38.0, 2),
        (6, 50.0, 2),
        (8, 38.0, 2),
        (11, 50.0, 1),
        (12, 45.0, 2),
        (14, 36.0, 2),
    ],
    &[
        (0, 34.0, 3),
        (3, 46.0, 1),
        (4, 34.0, 2),
        (6, 46.0, 2),
        (8, 34.0, 2),
        (11, 46.0, 1),
        (12, 41.0, 2),
        (14, 35.0, 2),
    ],
    &[
        (0, 36.0, 3),
        (3, 48.0, 1),
        (4, 36.0, 2),
        (6, 48.0, 2),
        (8, 36.0, 2),
        (11, 48.0, 1),
        (12, 43.0, 2),
        (14, 40.0, 2),
    ],
];
/// The sequence's notes over each bar's chord: F, Dm, Bb, C.
const ARP: [[f32; 4]; 4] = [
    [65.0, 69.0, 72.0, 76.0],
    [62.0, 65.0, 69.0, 72.0],
    [58.0, 62.0, 65.0, 69.0],
    [60.0, 64.0, 67.0, 70.0],
];

/// Notes that are sounding: (the step they end on, instrument, pitch).
pub type Held = Vec<(u32, u8, f32)>;

/// Everything due at sixteenth `at` (0 to [`STEPS`] inclusive: the last
/// only releases), handed to `send` in order.
pub fn step(band: &Band, at: u32, held: &mut Held, send: &mut impl FnMut(LiveEvent)) {
    held.retain(|&(end, instrument, pitch)| {
        if end <= at {
            send(LiveEvent::NoteOff { instrument, pitch });
        }
        end > at
    });
    if at >= STEPS {
        send(LiveEvent::AllNotesOff);
        return;
    }
    let (bar, s) = ((at / 16) as usize, at % 16);
    let mut note = |instrument: u8, pitch: f32, velocity: u8, length: u32| {
        send(LiveEvent::NoteOn {
            instrument,
            pitch,
            velocity,
        });
        held.push((at + length, instrument, pitch));
    };
    // Drums: four on the floor, hats off the beat, a backbeat from bar 3.
    if s % 4 == 0 {
        note(band.kick, 33.0, 120, 1);
    }
    if s % 4 == 2 {
        note(band.hat, 60.0, 90, 1);
    }
    if bar >= 2 && (s == 4 || s == 12) {
        note(band.snare, 55.0, 108, 1);
        note(band.wires, 60.0, 108, 1);
    }
    // Bass from bar 2, the sequence from bar 3.
    if bar >= 1 {
        for &(_, pitch, length) in BASS[bar % 4].iter().filter(|n| n.0 == s) {
            note(band.bass, pitch, 108, length);
        }
    }
    if bar >= 2 {
        let chord = ARP[bar % 4];
        let velocity = if matches!(s, 0 | 3 | 6 | 8 | 11 | 14) {
            104
        } else {
            78
        };
        note(
            band.seq,
            chord[[0, 1, 2, 3, 2, 1, 2, 3][(s % 8) as usize]],
            velocity,
            1,
        );
    }
    // The hands on the knobs, one move a step; the studio smooths between
    // them. The sequence's filter opens three octaves and its resonance
    // comes up; it drifts across the stereo field, a bar each way; the
    // bass opens a little with it.
    let turn = at as f32 / STEPS as f32;
    let seq = Target::Instrument(band.seq);
    let mut set = |target, param, value| {
        send(LiveEvent::Set {
            target,
            param,
            value,
        })
    };
    set(seq, Param::Cutoff, -1.0 + 3.0 * turn);
    set(seq, Param::Resonance, 0.3 * turn);
    set(
        seq,
        Param::Pan,
        0.6 * (std::f32::consts::TAU * at as f32 / 32.0).sin(),
    );
    set(Target::Instrument(band.bass), Param::Cutoff, turn);
}

/// A 32-bit float stereo WAV: what the studio rendered, with nothing lost.
pub fn write_wav(path: &str, rate: u32, interleaved: &[f32]) -> std::io::Result<()> {
    let data_len = u32::try_from(interleaved.len() * 4).map_err(std::io::Error::other)?;
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + data_len).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16_u32.to_le_bytes())?;
    out.write_all(&3_u16.to_le_bytes())?; // IEEE float
    out.write_all(&2_u16.to_le_bytes())?; // stereo
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 8).to_le_bytes())?; // bytes a second
    out.write_all(&8_u16.to_le_bytes())?; // bytes a frame
    out.write_all(&32_u16.to_le_bytes())?; // bits a sample
    out.write_all(b"data")?;
    out.write_all(&data_len.to_le_bytes())?;
    for sample in interleaved {
        out.write_all(&sample.to_le_bytes())?;
    }
    out.flush()
}
